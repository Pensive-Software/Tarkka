//! A `ForgeBackend` that answers from the ferry company's pull requests, a part at a time, and keeps
//! what's written on them.

use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context as _, Result, ensure};

use super::{
    as_of,
    pull_requests::{ME, busy, discussed, merged, unsaid},
};
use crate::{
    CommentOnForge, DiffLine, ForgeBackend, ForgeId, ForgeProblem, ForgeRepository, ForgeSignIn,
    NewComment, NewReview, NextPart, PullRequest, PullRequestPart, PullRequestSummary,
    PullRequests, Remark, ReviewComment, ReviewPlace, ReviewThread, ThreadOnForge, Verdict,
    WriteProblem,
};

/// The only host it knows. Every repository there has the same pull requests.
const HOST: &str = "github.com";
/// How many pull requests are in a part.
const PART: usize = 25;

#[derive(Debug)]
pub struct FakeForge {
    pulls: Mutex<PullRequests>,
    /// The ones the list leaves out, since they merged.
    merged: Vec<PullRequestSummary>,
    /// The ones that were read, with what was written on them since.
    said: Mutex<Vec<Said>>,
    failing: Mutex<Option<ForgeProblem>>,
    failing_writes: Mutex<Option<WriteProblem>>,
    failing_reads: Mutex<Option<ForgeProblem>>,
    loses_writes: AtomicBool,
    pictures_read: Mutex<Vec<String>>,
}

#[derive(Debug)]
struct Said {
    full: PullRequest,
    /// Whether the person has an unsent review of it.
    in_review: bool,
    /// How many things were written.
    written: usize,
}

impl Default for FakeForge {
    fn default() -> Self {
        Self {
            merged: merged(),
            ..Self::new(busy())
        }
    }
}

impl FakeForge {
    pub fn new(pulls: PullRequests) -> Self {
        Self {
            pulls: Mutex::new(pulls),
            merged: Vec::new(),
            said: Mutex::default(),
            failing: Mutex::default(),
            failing_writes: Mutex::default(),
            failing_reads: Mutex::default(),
            loses_writes: AtomicBool::default(),
            pictures_read: Mutex::default(),
        }
    }

    /// Has only the pull request that `full` is everything about.
    pub fn of(full: PullRequest) -> Self {
        let forge = Self::new(PullRequests {
            me: ME.into(),
            open: vec![full.pull.clone()],
            unread: HashSet::new(),
        });
        forge
            .said
            .lock()
            .expect("not poisoned")
            .push(Said::new(full));
        forge
    }

    /// Answers with `pulls` from now on, as after someone pushes or merges.
    pub fn serve(&self, pulls: PullRequests) {
        *self.pulls.lock().expect("not poisoned") = pulls;
    }

    /// Moves the threads on `path` one line down, as GitHub does when someone pushes a commit that
    /// adds a line above them.
    pub fn move_down(&self, path: &Path) {
        let mut said = self.said.lock().expect("not poisoned");
        let threads = said.iter_mut().flat_map(|said| &mut said.full.threads);
        for thread in threads.filter(|thread| thread.path == path) {
            if let ReviewPlace::Lines { first, last } = &mut thread.place {
                for line in [first, last] {
                    if let DiffLine::New(line) = line {
                        *line += 1;
                    }
                }
            }
        }
    }

    /// Every read and write fails with `problem` from now on, or works again with `None`.
    pub fn fail(&self, problem: Option<ForgeProblem>) {
        *self.failing.lock().expect("not poisoned") = problem;
    }

    /// Every write fails with `problem` from now on, or works again with `None`. One that's
    /// [`WriteProblem::Unanswered`] is kept all the same, unless it [loses](Self::lose_writes) them.
    pub fn fail_writes(&self, problem: Option<WriteProblem>) {
        *self.failing_writes.lock().expect("not poisoned") = problem;
    }

    /// From now on it never got a write that's [`WriteProblem::Unanswered`].
    pub fn lose_writes(&self) {
        self.loses_writes.store(true, Ordering::Relaxed);
    }

    /// Reading any one pull request fails with `problem` from now on, or works again with `None`.
    pub fn fail_reads(&self, problem: Option<ForgeProblem>) {
        *self.failing_reads.lock().expect("not poisoned") = problem;
    }

    /// The names whose pictures were read. A name is in here twice when that picture was read twice.
    pub fn pictures_read(&self) -> Vec<String> {
        self.pictures_read.lock().expect("not poisoned").clone()
    }

    fn refuse(&self) -> Result<()> {
        match self.failing.lock().expect("not poisoned").clone() {
            Some(problem) => Err(problem.into()),
            None => Ok(()),
        }
    }

    /// Changes the pull request that `is_it` picks out of the ones that were read.
    fn write<T>(
        &self,
        is_it: impl Fn(&PullRequest) -> bool,
        write: impl FnOnce(&mut Said) -> Result<T>,
    ) -> Result<T> {
        self.refuse()?;
        let problem = *self.failing_writes.lock().expect("not poisoned");
        let lost = self.loses_writes.load(Ordering::Relaxed);
        if let Some(problem) = problem.filter(|it| lost || *it != WriteProblem::Unanswered) {
            return Err(problem.into());
        }
        let mut said = self.said.lock().expect("not poisoned");
        let said = said.iter_mut().find(|said| is_it(&said.full));
        let written = write(said.context(WriteProblem::Gone)?)?;
        problem.map_or(Ok(written), |problem| Err(problem.into()))
    }

    fn whole_stack(
        &self,
        of: &PullRequestSummary,
        pulls: &PullRequests,
    ) -> Vec<PullRequestSummary> {
        let merged = self.merged.iter();
        let merged = merged.filter(|pull| !of.stack.is_empty() && pull.stack == of.stack);
        let open = of.stack.iter().filter_map(|&number| pulls.get(number));
        let stack = merged.chain(open).cloned();
        stack.map(PullRequestSummary::brief).collect()
    }

    fn me(&self) -> String {
        self.pulls.lock().expect("not poisoned").me.to_string()
    }
}

impl Said {
    fn new(full: PullRequest) -> Self {
        let mut said = Self {
            full,
            in_review: false,
            written: 0,
        };
        said.in_review = said.has_unsent();
        said
    }

    /// What the forge knows about each comment that waits for a review.
    fn unsent(&mut self) -> impl Iterator<Item = &mut CommentOnForge> {
        let comments = self.full.threads.iter_mut();
        let comments = comments.flat_map(|thread| &mut thread.comments);
        let on_forge = comments.filter_map(|comment| comment.on_forge.as_mut());
        on_forge.filter(|comment| comment.pending)
    }

    fn has_unsent(&mut self) -> bool {
        self.unsent().next().is_some()
    }

    fn new_id(&mut self) -> ForgeId {
        self.written += 1;
        ForgeId(format!(
            "written-{}-{}",
            self.full.pull.number, self.written
        ))
    }

    fn comment(&mut self, author: String, text: &str) -> ReviewComment {
        ReviewComment {
            author,
            text: text.into(),
            on_forge: Some(CommentOnForge {
                id: self.new_id(),
                at: as_of(),
                pending: self.in_review,
            }),
        }
    }
}

/// A picture of the sun over the sea, as an image file. `name` decides the colors and where the sun is,
/// so people can be told apart. The file is a PPM, which is only a short header and then the pixels.
fn invented_picture(name: &str) -> Vec<u8> {
    const SIDE: usize = 80;
    let sum = name.bytes().fold(7_usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte.into())
    });
    let sky = [
        [250, 190, 150],
        [150, 200, 240],
        [90, 80, 140],
        [240, 220, 170],
    ][sum % 4];
    let sea = [[30, 70, 110], [20, 110, 120], [60, 50, 90]][sum / 4 % 3];
    let sun = [[255, 240, 200], [240, 90, 70]][sum / 12 % 2];
    let (across, down) = (25 + sum / 24 % 30, 22 + sum / 720 % 18);
    let mut file = format!("P6 {SIDE} {SIDE} 255\n").into_bytes();
    for at in 0..SIDE * SIDE {
        let (x, y) = (at % SIDE, at / SIDE);
        let from_sun = x.abs_diff(across).pow(2) + y.abs_diff(down).pow(2);
        file.extend(match () {
            () if y > 48 => sea,
            () if from_sun < 180 => sun,
            () => sky,
        });
    }
    file
}

fn has_thread(id: &ForgeId) -> impl Fn(&ReviewThread) -> bool {
    move |thread| thread.on_forge.as_ref().is_some_and(|it| it.id == *id)
}

fn has_comment(id: &ForgeId) -> impl Fn(&ReviewComment) -> bool {
    move |comment| comment.on_forge.as_ref().is_some_and(|it| it.id == *id)
}

impl ForgeBackend for FakeForge {
    fn sign_in(&self) -> ForgeSignIn {
        ForgeSignIn {
            command: "gh auth login",
            site: "cli.github.com",
            variable: "GH_TOKEN",
        }
    }

    fn find(&self, remotes: &[String]) -> Result<Option<ForgeRepository>> {
        Ok(remotes.iter().find_map(|remote| {
            let (host, path) = remote.split_once('/')?;
            (host == HOST).then(|| ForgeRepository {
                remote: remote.clone(),
                path: path.into(),
                issues: format!("https://{remote}/issues/"),
            })
        }))
    }

    fn open_pull_requests(
        &self,
        _: &ForgeRepository,
        after: Option<&NextPart>,
    ) -> Result<PullRequestPart> {
        self.refuse()?;
        let pulls = self.pulls.lock().expect("not poisoned");
        let open = &pulls.open;
        let start = after.map_or(Ok(0), |NextPart(start)| start.parse())?;
        let end = open.len().min(start + PART);
        Ok(PullRequestPart {
            me: pulls.me.clone(),
            pulls: open[start..end].to_vec(),
            total: open.len(),
            next: (end < open.len()).then(|| NextPart(end.to_string())),
        })
    }

    fn pull_request(&self, _: &ForgeRepository, number: usize) -> Result<PullRequest> {
        self.refuse()?;
        if let Some(problem) = self.failing_reads.lock().expect("not poisoned").clone() {
            return Err(problem.into());
        }
        let pulls = self.pulls.lock().expect("not poisoned");
        let mut merged = self.merged.iter();
        let pull = (pulls.get(number)).or_else(|| merged.find(|pull| pull.number == number));
        let pull = pull.with_context(|| format!("there's no pull request #{number}"))?;
        let mut all = self.said.lock().expect("not poisoned");
        if let Some(said) = all.iter_mut().find(|said| said.full.pull.id == pull.id) {
            if said.full.pull != *pull {
                let mut commits = std::mem::take(&mut said.full.commits);
                if said.full.pull.head_commit != pull.head_commit {
                    commits.extend(unsaid(pull.clone()).commits);
                }
                said.full = PullRequest {
                    commits,
                    description: std::mem::take(&mut said.full.description),
                    threads: std::mem::take(&mut said.full.threads),
                    remarks: std::mem::take(&mut said.full.remarks),
                    stack: std::mem::take(&mut said.full.stack),
                    ..unsaid(pull.clone())
                };
            }
            return Ok(said.full.clone());
        }
        let discussed = discussed();
        let full = match *pull == discussed.pull {
            true => discussed,
            false => PullRequest {
                stack: self.whole_stack(pull, &pulls),
                ..unsaid(pull.clone())
            },
        };
        all.push(Said::new(full.clone()));
        Ok(full)
    }

    /// Everyone has a picture except the bot, so mocks also show an avatar without a picture.
    fn has_picture(&self, name: &str) -> bool {
        name != "coverage-bot"
    }

    fn picture(&self, name: &str) -> Result<Vec<u8>> {
        let mut pictures_read = self.pictures_read.lock().expect("not poisoned");
        pictures_read.push(name.into());
        drop(pictures_read);
        self.refuse()?;
        Ok(invented_picture(name))
    }

    /// It doesn't have the changes themselves, so it takes comments further away too.
    fn comment_reach(&self) -> usize {
        3
    }

    fn save_comment(
        &self,
        pull: &ForgeId,
        commit: &str,
        comment: &NewComment,
    ) -> Result<ReviewThread> {
        let me = self.me();
        self.write(
            |full| full.pull.id == *pull,
            |said| {
                let pull = &said.full.pull;
                let place = match comment.lines {
                    Some((first, last)) => ReviewPlace::Lines { first, last },
                    None => ReviewPlace::File,
                };
                ensure!(
                    pull.paths.paths().contains(&comment.path),
                    WriteProblem::NoPlace
                );
                ensure!(
                    place == ReviewPlace::File || pull.head_commit == commit,
                    WriteProblem::NewerCommits
                );
                said.in_review = true;
                let first = said.comment(me, &comment.text);
                let thread = ReviewThread {
                    on_forge: Some(ThreadOnForge {
                        id: said.new_id(),
                        can_reply: true,
                        can_resolve: false,
                    }),
                    ..ReviewThread::local(comment.path.clone(), place, vec![first])
                };
                said.full.threads.push(thread.clone());
                Ok(thread)
            },
        )
    }

    fn edit_comment(&self, id: &ForgeId, text: &str) -> Result<ReviewComment> {
        let in_thread = |thread: &ReviewThread| thread.comments.iter().any(has_comment(id));
        self.write(
            |full| full.threads.iter().any(in_thread),
            |said| {
                let threads = said.full.threads.iter_mut();
                let mut comments = threads.flat_map(|thread| &mut thread.comments);
                let comment = comments.find(|comment| has_comment(id)(comment));
                let comment = comment.context(WriteProblem::Gone)?;
                comment.text = text.into();
                Ok(comment.clone())
            },
        )
    }

    fn delete_comment(&self, id: &ForgeId) -> Result<()> {
        let in_thread = |thread: &ReviewThread| thread.comments.iter().any(has_comment(id));
        let deleted = self.write(
            |full| full.threads.iter().any(in_thread),
            |said| {
                for thread in &mut said.full.threads {
                    thread.comments.retain(|comment| !has_comment(id)(comment));
                }
                let threads = &mut said.full.threads;
                threads.retain(|thread| !thread.comments.is_empty());
                said.in_review = said.has_unsent();
                Ok(())
            },
        );
        match deleted {
            Err(error) if error.downcast_ref() == Some(&WriteProblem::Gone) => Ok(()),
            deleted => deleted,
        }
    }

    fn reply(
        &self,
        pull: &ForgeId,
        id: &ForgeId,
        text: &str,
        in_review: bool,
    ) -> Result<ReviewComment> {
        let me = self.me();
        self.write(
            |full| full.pull.id == *pull && full.threads.iter().any(has_thread(id)),
            |said| {
                said.in_review |= in_review;
                let reply = said.comment(me, text);
                let mut threads = said.full.threads.iter_mut();
                let thread = threads.find(|thread| has_thread(id)(thread));
                let thread = thread.context(WriteProblem::Gone)?;
                thread.comments.push(reply.clone());
                Ok(reply)
            },
        )
    }

    fn set_resolved(&self, id: &ForgeId, resolved: bool) -> Result<()> {
        self.write(
            |full| full.threads.iter().any(has_thread(id)),
            |said| {
                let mut threads = said.full.threads.iter_mut();
                let thread = threads.find(|thread| has_thread(id)(thread));
                thread.context(WriteProblem::Gone)?.resolved = resolved;
                Ok(())
            },
        )
    }

    fn takes_own_verdict(&self) -> bool {
        false
    }

    fn takes_empty(&self, verdict: Verdict) -> bool {
        verdict == Verdict::Approved
    }

    fn send_review(&self, pull: &ForgeId, _: &str, review: &NewReview) -> Result<()> {
        let me = self.me();
        let NewReview { verdict, text } = review.clone();
        let (takes_own, takes_empty) = (self.takes_own_verdict(), self.takes_empty(verdict));
        self.write(
            |full| full.pull.id == *pull,
            |said| {
                let own = said.full.pull.author.as_ref() == me;
                ensure!(
                    verdict == Verdict::Commented || !own || takes_own,
                    "it's your own pull request"
                );
                ensure!(
                    takes_empty || said.in_review || !text.trim().is_empty(),
                    "there's nothing to send"
                );
                said.unsent().for_each(|comment| comment.pending = false);
                said.in_review = false;
                if verdict != Verdict::Commented || !text.is_empty() {
                    let remark = Remark {
                        id: said.new_id(),
                        author: me,
                        by_bot: false,
                        text,
                        at: as_of(),
                        verdict: Some(verdict),
                    };
                    said.full.remarks.push(remark);
                }
                Ok(())
            },
        )
    }
}

#[cfg(test)]
mod tests;
