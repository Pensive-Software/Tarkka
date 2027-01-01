//! A `ForgeBackend` that answers from the ferry company's pull requests, a part at a time, and keeps
//! what's written on them.

use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use anyhow::{Context as _, Result, ensure};
use image::{ImageFormat, Rgb, RgbImage};

use super::{
    as_of,
    changes::OPEN_PALETTE,
    pull_requests::{ME, busy, discussed, merged, unsaid},
};
use crate::{
    Block, CommentOnForge, DiffLine, DropReason, Dropped, ForgeBackend, ForgeId, ForgeProblem,
    ForgeRepository, ForgeSignIn, Merge, MergeMethod, MergePlan, MergeQueue, Mergeable, MergedBy,
    NewComment, NewReview, NextPart, PullRequest, PullRequestPart, PullRequestState,
    PullRequestSummary, PullRequests, Remark, ReviewComment, ReviewPlace, ReviewThread,
    StateChange, ThreadOnForge, UnderBlock, Verdict, WriteProblem, merging_before,
};

/// The only host it knows. Every repository there has the same pull requests.
const HOST: &str = "github.com";
/// How many pull requests are in a part.
const PART: usize = 25;

#[derive(Debug)]
pub struct FakeForge {
    pulls: Mutex<Pulls>,
    /// The ones that were read, with what was written on them since.
    said: Mutex<Vec<Said>>,
    failing: Mutex<Option<ForgeProblem>>,
    failing_writes: Mutex<Option<WriteProblem>>,
    failing_reads: Mutex<Option<ForgeProblem>>,
    loses_writes: AtomicBool,
    pictures_read: Mutex<Vec<String>>,
    images_read: Mutex<Vec<String>>,
    /// What the person merged, and how.
    merges: Mutex<Vec<(usize, Merge)>>,
    merging_by: Mutex<Option<MergeMethod>>,
    reads: AtomicUsize,
    late: AtomicUsize,
    /// The number of the pull request that brought each of these commits.
    brought: Mutex<HashMap<String, usize>>,
}

#[derive(Debug)]
struct Pulls {
    listed: PullRequests,
    /// The ones that merged or were closed.
    unlisted: Vec<PullRequestSummary>,
    /// The numbers in each stack, from the one that merges first.
    stacks: Vec<Vec<usize>>,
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
        let forge = Self::with(Pulls::new(busy(), merged()));
        forge.bring(OPEN_PALETTE, 880);
        forge
    }
}

impl Pulls {
    /// Those in `unlisted` go under the open ones with the same stack.
    fn new(listed: PullRequests, unlisted: Vec<PullRequestSummary>) -> Self {
        let mut stacks = Vec::new();
        for pull in &listed.open {
            let under = unlisted.iter().filter(|it| it.stack == pull.stack);
            let numbers = under.map(|it| it.number).chain(pull.stack.iter().copied());
            let numbers: Vec<_> = numbers.collect();
            if !pull.stack.is_empty() && !stacks.contains(&numbers) {
                stacks.push(numbers);
            }
        }
        Self {
            listed,
            unlisted,
            stacks,
        }
    }

    fn get(&self, number: usize) -> Option<&PullRequestSummary> {
        let mut unlisted = self.unlisted.iter();
        (self.listed.get(number)).or_else(|| unlisted.find(|pull| pull.number == number))
    }

    /// Everything in the stack `number` is in.
    fn stack_of(&self, number: usize) -> Vec<PullRequestSummary> {
        let mut stacks = self.stacks.iter();
        let stack = stacks.find(|stack| stack.contains(&number)).into_iter();
        let pulls = stack.flatten().filter_map(|&number| self.get(number));
        pulls.cloned().map(PullRequestSummary::brief).collect()
    }

    fn find(&self, id: &ForgeId) -> Result<&PullRequestSummary> {
        let mut all = self.listed.open.iter().chain(&self.unlisted);
        all.find(|pull| pull.id == *id).context(WriteProblem::Gone)
    }

    fn change(&mut self, id: &ForgeId, change: StateChange) -> Result<()> {
        let mut pull = self.find(id)?.clone();
        ensure!(
            StateChange::open_to(&pull, false).contains(&change),
            "it's like that already"
        );
        let open = &mut self.listed.open;
        let at = open.iter().position(|it| it.id == *id).unwrap_or(0);
        open.retain(|it| it.id != *id);
        self.unlisted.retain(|it| it.id != *id);
        pull.change(change);
        match pull.state {
            PullRequestState::Open => open.insert(at, pull),
            _ => self.unlisted.push(pull),
        }
        self.count_open_in_stacks();
        Ok(())
    }

    /// Merges `number` and those under it. The one above goes on their base instead.
    fn merge(&mut self, number: usize) {
        let stack = self.stack_of(number);
        let under = merging_before(&stack, number).map(|pull| pull.number);
        let mut base = None;
        for number in under.chain([number]) {
            let open = &mut self.listed.open;
            let at = open.iter().position(|pull| pull.number == number);
            let mut merged = open.remove(at.expect("only an open one merges"));
            merged.state = PullRequestState::Merged;
            base.get_or_insert(merged.base.clone());
            self.unlisted.push(merged);
        }
        let last = stack.iter().position(|pull| pull.number == number);
        let above = last.and_then(|last| stack.get(last + 1));
        let mut open = self.listed.open.iter_mut();
        let above = above.and_then(|above| open.find(|pull| pull.number == above.number));
        if let (Some(above), Some(base)) = (above, base) {
            above.base = base;
        }
        self.count_open_in_stacks();
    }

    fn count_open_in_stacks(&mut self) {
        for stack in &self.stacks {
            let open = stack.iter().filter(|&&it| self.listed.get(it).is_some());
            let open: Vec<_> = open.copied().collect();
            let all = self.listed.open.iter_mut().chain(&mut self.unlisted);
            for pull in all.filter(|pull| stack.contains(&pull.number)) {
                pull.stack.clone_from(&open);
            }
        }
    }
}

impl FakeForge {
    pub fn new(pulls: PullRequests) -> Self {
        Self::with(Pulls::new(pulls, Vec::new()))
    }

    fn with(pulls: Pulls) -> Self {
        Self {
            pulls: Mutex::new(pulls),
            said: Mutex::default(),
            failing: Mutex::default(),
            failing_writes: Mutex::default(),
            failing_reads: Mutex::default(),
            loses_writes: AtomicBool::default(),
            pictures_read: Mutex::default(),
            images_read: Mutex::default(),
            merges: Mutex::default(),
            merging_by: Mutex::default(),
            reads: AtomicUsize::default(),
            late: AtomicUsize::default(),
            brought: Mutex::default(),
        }
    }

    /// Has only the pull request that `full` is everything about, and the others in its stack.
    pub fn of(full: PullRequest) -> Self {
        let others = full.stack.iter().filter(|it| it.number != full.pull.number);
        let others = others.map(|it| PullRequestSummary {
            stack: full.pull.stack.clone(),
            ..it.clone()
        });
        let all = [full.pull.clone()].into_iter().chain(others);
        let (open, unlisted) = all.partition(|pull| pull.state == PullRequestState::Open);
        let listed = PullRequests {
            me: ME.into(),
            open,
            unread: HashSet::new(),
        };
        let forge = Self::with(Pulls {
            listed,
            unlisted,
            stacks: vec![full.stack.iter().map(|pull| pull.number).collect()],
        });
        forge
            .said
            .lock()
            .expect("not poisoned")
            .push(Said::new(full));
        forge
    }

    /// Says from now on that `commit` came with that pull request.
    pub fn bring(&self, commit: &str, number: usize) {
        let mut brought = self.brought.lock().expect("not poisoned");
        brought.insert(commit.into(), number);
    }

    /// `full` is everything about each of `pulls`.
    pub fn with_all(pulls: PullRequests, full: Vec<PullRequest>) -> Self {
        let mut forge = Self::new(pulls);
        forge.said = Mutex::new(full.into_iter().map(Said::new).collect());
        forge
    }

    /// Answers with `pulls` from now on, as after someone pushes or merges.
    pub fn serve(&self, pulls: PullRequests) {
        let mut known = self.pulls.lock().expect("not poisoned");
        *known = Pulls::new(pulls, std::mem::take(&mut known.unlisted));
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

    /// The next one that's merged still was by `method`, from an earlier time it was asked for.
    pub fn start_merging(&self, method: MergeMethod) {
        *self.merging_by.lock().expect("not poisoned") = Some(method);
    }

    /// Reading any one pull request fails with `problem` from now on, or works again with `None`.
    pub fn fail_reads(&self, problem: Option<ForgeProblem>) {
        *self.failing_reads.lock().expect("not poisoned") = problem;
    }

    /// How often any one pull request was read, or tried to be.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }

    /// The next `reads` of one in the merge queue don't show it there yet.
    pub fn show_queue_late(&self, reads: usize) {
        self.late.store(reads, Ordering::Relaxed);
    }

    /// What was merged, in order, without those under it.
    pub fn merges(&self) -> Vec<(usize, Merge)> {
        self.merges.lock().expect("not poisoned").clone()
    }

    /// Gives the branch that `number` ends up on a merge queue.
    pub fn add_queue(&self, repository: &ForgeRepository, number: usize) {
        let full = self.pull_request(repository, number).expect("it's there");
        let stack = full.stack.iter().map(|pull| pull.number);
        for number in stack.chain([number]) {
            self.pull_request(repository, number).expect("it's there");
            self.change(number, |full| full.queue = Some(MergeQueue::default()));
        }
    }

    /// Has `number` leave the merge queue without merging, and those above it with it.
    pub fn drop_from_queue(&self, number: usize, why: DropReason) {
        let stack = self.pulls.lock().expect("not poisoned").stack_of(number);
        let above = stack.iter().skip_while(|pull| pull.number != number);
        let above: Vec<_> = above.skip(1).map(|pull| pull.number).collect();
        let for_those = match &why {
            DropReason::Closed | DropReason::TakenOut(_) => why.clone(),
            _ => DropReason::Under,
        };
        self.take_out(&[number], Some(why));
        self.take_out(&above, Some(for_those));
    }

    /// Takes those of `numbers` out of the merge queue that are in it, and gives whether any was. `why`
    /// is what it says of that.
    fn take_out(&self, numbers: &[usize], why: Option<DropReason>) -> bool {
        let mut said = self.said.lock().expect("not poisoned");
        let all = said.iter_mut().map(|said| &mut said.full);
        let queued = all.filter(|it| numbers.contains(&it.pull.number) && it.queued().is_some());
        let taken = queued.map(|full| {
            leave_queue(full);
            let queue = full.queue.as_mut().expect("it was in one");
            queue.dropped = why.clone().map(|why| Dropped { at: as_of(), why });
        });
        taken.count() > 0
    }

    fn change(&self, number: usize, change: impl FnOnce(&mut PullRequest)) {
        let mut said = self.said.lock().expect("not poisoned");
        let mut all = said.iter_mut().map(|said| &mut said.full);
        let full = all.find(|full| full.pull.number == number);
        change(full.expect("it was read"));
    }

    /// The names whose pictures were read. A name is in here twice when that picture was read twice.
    pub fn pictures_read(&self) -> Vec<String> {
        self.pictures_read.lock().expect("not poisoned").clone()
    }

    /// The same for images in Markdown, by their address there.
    pub fn images_read(&self) -> Vec<String> {
        self.images_read.lock().expect("not poisoned").clone()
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
        let unanswered = self.refuse_write()?;
        let mut said = self.said.lock().expect("not poisoned");
        let said = said.iter_mut().find(|said| is_it(&said.full));
        let written = write(said.context(WriteProblem::Gone)?)?;
        unanswered.map_or(Ok(written), |problem| Err(problem.into()))
    }

    /// Fails when nothing may be written. Otherwise gives what to answer with once it is, if that's
    /// [`WriteProblem::Unanswered`].
    fn refuse_write(&self) -> Result<Option<WriteProblem>> {
        self.refuse()?;
        let problem = *self.failing_writes.lock().expect("not poisoned");
        let lost = self.loses_writes.load(Ordering::Relaxed);
        match problem {
            Some(problem) if lost || problem != WriteProblem::Unanswered => Err(problem.into()),
            _ => Ok(problem),
        }
    }

    fn me(&self) -> String {
        let pulls = self.pulls.lock().expect("not poisoned");
        pulls.listed.me.to_string()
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

/// `full`, which can't merge while one under it can't.
fn with_those_under(mut full: PullRequest) -> PullRequest {
    let blocked = merging_before(&full.stack, full.pull.number)
        .find_map(|under| Some(Block::Under(under.number, UnderBlock::of(under)?)));
    if let (Some(mergeable), Some(block)) = (&mut full.mergeable, blocked) {
        *mergeable = Mergeable::Blocked(block);
    }
    full
}

fn leave_queue(full: &mut PullRequest) {
    full.change(StateChange::LeaveQueue);
    full.mergeable = full.mergeable.map(|_| Mergeable::Ready);
}

fn can_merge(full: &PullRequest, plan: &MergePlan) -> Result<()> {
    let now = full.merge_plan(full.pull.head_commit.clone());
    ensure!(now.commit == plan.commit, WriteProblem::NewerCommits);
    ensure!(now == *plan, WriteProblem::MergesOtherwise);
    ensure!(
        matches!(full.mergeable, Some(Mergeable::Ready | Mergeable::Unknown)),
        "it can't merge yet"
    );
    Ok(())
}

/// A picture of the sun over the sea, as an image file. `name` decides the colors and where the sun is,
/// so people can be told apart.
fn invented_picture(name: &str, (width, height): (u32, u32)) -> Vec<u8> {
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
    let picture = RgbImage::from_fn(width, height, |x, y| {
        // The places below are on a picture 80 pixels tall.
        let (x, y) = (x * 80 / height, y * 80 / height);
        let from_sun = x.abs_diff(across as u32).pow(2) + y.abs_diff(down as u32).pow(2);
        Rgb(match () {
            () if y > 48 => sea,
            () if from_sun < 180 => sun,
            () => sky,
        })
    });
    let mut file = Cursor::new(Vec::new());
    let written = picture.write_to(&mut file, ImageFormat::Png);
    written.expect("it's written to memory");
    file.into_inner()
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
        let pulls = &pulls.listed;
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
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.refuse()?;
        if let Some(problem) = self.failing_reads.lock().expect("not poisoned").clone() {
            return Err(problem.into());
        }
        let pulls = self.pulls.lock().expect("not poisoned");
        let pull = pulls.get(number);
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
                    queue: said.full.queue.take(),
                    ..unsaid(pull.clone())
                };
                if said.full.queued().is_some() {
                    said.full.follow_state();
                }
            }
            said.full.stack = pulls.stack_of(number);
            let mut full = said.full.clone();
            let late = self.late.load(Ordering::Relaxed);
            if full.queued().is_some() && late > 0 {
                self.late.store(late - 1, Ordering::Relaxed);
                leave_queue(&mut full);
            }
            return Ok(with_those_under(full));
        }
        let discussed = discussed();
        let full = match *pull == discussed.pull {
            true => discussed,
            false => PullRequest {
                stack: pulls.stack_of(number),
                ..unsaid(pull.clone())
            },
        };
        all.push(Said::new(full.clone()));
        Ok(with_those_under(full))
    }

    fn came_with(&self, _: &ForgeRepository, commit: &str) -> Result<Option<PullRequestSummary>> {
        self.refuse()?;
        let brought = self.brought.lock().expect("not poisoned");
        let pulls = self.pulls.lock().expect("not poisoned");
        let mut all = pulls.listed.open.iter().chain(&pulls.unlisted);
        let pull = match brought.get(commit) {
            Some(&number) => pulls.get(number),
            None => all.find(|pull| pull.head_commit == commit),
        };
        Ok(pull.cloned().map(PullRequestSummary::brief))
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
        Ok(invented_picture(name, (80, 80)))
    }

    fn image(&self, _: &ForgeRepository, source: &str) -> Result<Vec<u8>> {
        let mut images_read = self.images_read.lock().expect("not poisoned");
        images_read.push(source.into());
        drop(images_read);
        self.refuse()?;
        Ok(match source {
            _ if source.ends_with(".zip") => b"PK".to_vec(),
            _ if source.ends_with(".svg") => b"<svg/>".to_vec(),
            _ if source.ends_with("badge.png") => invented_picture(source, (140, 20)),
            _ if source.ends_with("small.png") => invented_picture(source, (120, 80)),
            _ => invented_picture(source, (1200, 750)),
        })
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

    fn change_state(&self, pull: &ForgeId, change: StateChange) -> Result<()> {
        let unanswered = self.refuse_write()?;
        let mut pulls = self.pulls.lock().expect("not poisoned");
        let number = pulls.find(pull)?.number;
        let stack = pulls.stack_of(number);
        if change != StateChange::LeaveQueue {
            pulls.change(pull, change)?;
        }
        drop(pulls);
        match change {
            StateChange::LeaveQueue => {
                ensure!(self.take_out(&[number], None), "it isn't in the queue");
                self.take_out(&Vec::from_iter(stack.iter().map(|it| it.number)), None);
            }
            StateChange::Close => self.drop_from_queue(number, DropReason::Closed),
            _ => {}
        }
        unanswered.map_or(Ok(()), |problem| Err(problem.into()))
    }

    fn merge(
        &self,
        repository: &ForgeRepository,
        plan: &MergePlan,
        merge: &Merge,
    ) -> Result<Option<MergeMethod>> {
        let number = plan.number;
        let unanswered = self.refuse_write()?;
        let full = self.pull_request(repository, number);
        let full = full.map_err(|_| WriteProblem::Gone)?;
        let mut method = None;
        if full.pull.state != PullRequestState::Merged {
            let started = self.merging_by.lock().expect("not poisoned").take();
            method = Some(started.unwrap_or(merge.method));
            can_merge(&full, plan)?;
            ensure!(full.queue.is_none(), "it has to go through the queue");
            ensure!(
                full.ways.iter().any(|way| way.method == merge.method),
                "this repository doesn't merge like that"
            );
            self.pulls.lock().expect("not poisoned").merge(number);
            self.pull_request(repository, number)?;
            let merged = MergedBy {
                name: self.me().into(),
                at: as_of(),
            };
            let mut said = self.said.lock().expect("not poisoned");
            let mut all = said.iter_mut().map(|said| &mut said.full);
            if let Some(full) = all.find(|full| full.pull.number == number) {
                full.merged = Some(merged);
            }
            let mut merges = self.merges.lock().expect("not poisoned");
            merges.push((number, merge.clone()));
        }
        unanswered.map_or(Ok(method), |problem| Err(problem.into()))
    }

    fn enqueue(&self, repository: &ForgeRepository, plan: &MergePlan) -> Result<()> {
        let number = plan.number;
        let unanswered = self.refuse_write()?;
        let full = self.pull_request(repository, number);
        let full = full.map_err(|_| WriteProblem::Gone)?;
        if full.queued().is_none() {
            can_merge(&full, plan)?;
            ensure!(full.queue.is_some(), "it has no queue to go through");
            for (at, &number) in plan.under.iter().chain([&number]).enumerate() {
                self.pull_request(repository, number)?;
                self.change(number, |full| {
                    full.enqueue();
                    let queue = full.queue.as_mut().expect("its base has one");
                    queue.dropped = None;
                    let place = queue.place.as_mut().expect("it was just added");
                    place.position = Some(at + 1);
                });
            }
        }
        unanswered.map_or(Ok(()), |problem| Err(problem.into()))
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
