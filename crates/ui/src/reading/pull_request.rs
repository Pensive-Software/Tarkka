//! A pull request that reads itself: its files from Git, and what was said about it from its forge.

use std::{collections::HashSet, path::PathBuf, rc::Rc, time::SystemTime};

use anyhow::Result;
use gpui::{App, Context, Entity, Task};
use model::{
    CommentsOn, Comparison, LivePullRequest, OpenPage, Projects, PullRequest, PullRequestCommits,
    PullRequestSummary, Unread,
};

use super::{
    ReadingEvent, ReadingView, Subject, loading::Loading, merging::Merging, overview::Overview,
    replying::Replying, review::Reviewing, stack::Stack,
};
use crate::sign_in::{SignIn, StepEnded};

/// What only the page of a pull request has.
pub(super) struct PullRequestPage {
    pub forge: Entity<LivePullRequest>,
    _open_page: OpenPage,
    /// A worktree of the repository it's open in.
    worktree: PathBuf,
    /// The commits that the files on the page are from.
    pub commits: PullRequestCommits,
    /// The commits to read files from. They differ from `commits` from when the person asks for newer
    /// ones until those are on the page.
    wanted_commits: PullRequestCommits,
    /// The commits of the files that go on the page once they're read.
    incoming_commits: PullRequestCommits,
    pub sign_in: Entity<SignIn>,
    /// Whether the forge hasn't answered yet.
    asking: bool,
    _reading: Task<()>,
    /// Over the files.
    pub overview: Overview,
    pub stack: Stack,
    pub replying: Replying,
    pub reviewing: Reviewing,
    pub merging: Merging,
}

/// The files of `commits`, while Git compares them.
struct Comparing {
    commits: PullRequestCommits,
    task: Task<Result<Comparison>>,
}

impl PullRequestPage {
    fn compare(&self, projects: &Entity<Projects>, cx: &mut App) -> Comparing {
        let commits = self.wanted_commits.clone();
        let task = projects.update(cx, |projects, cx| {
            projects.compare(&self.worktree, commits.clone(), cx)
        });
        Comparing { commits, task }
    }
}

impl ReadingView {
    /// Shows what the list knows of it, `pull`, until `forge` has the rest, or what `forge` read
    /// before when that's as new. Reads the files in
    /// `worktree`, downloading them first when its repository lacks them.
    pub fn pull_request(
        pull: PullRequestSummary,
        forge: Entity<LivePullRequest>,
        worktree: PathBuf,
        projects: Entity<Projects>,
        sign_in: Entity<SignIn>,
        cx: &mut Context<Self>,
    ) -> Self {
        let known = forge.read(cx).known().full().map(|full| full.pull.clone());
        let known = known.filter(|known| known.updated >= pull.updated);
        let pull = known.unwrap_or(pull);
        let subject = Subject::PullRequest {
            number: pull.number,
            title: pull.title.to_string(),
            source: None,
        };
        let repository = forge.read(cx).repository().clone();
        let on = CommentsOn::PullRequest {
            repository: repository.clone(),
            number: pull.number,
        };
        let mut view = Self::still_reading(subject, projects, cx).keeps_unsent(on, cx);
        view.comments.issues = Some(repository.issues.clone());
        cx.observe(&forge, |this, _, cx| {
            this.show_newer(cx);
            this.show_pending(cx);
            this.show_replies(cx);
            this.show_review(cx);
            this.show_messages(cx);
        })
        .detach();
        cx.subscribe(&forge, |this, _, sent, cx| this.review_sent(sent, cx))
            .detach();
        cx.observe(&sign_in, |this, _, cx| this.explain_again(cx))
            .detach();
        cx.subscribe(&sign_in, |this, _, _: &StepEnded, cx| {
            if let Some(Unread::Problem(_)) = this.unread() {
                this.read_itself(cx);
            }
        })
        .detach();
        let commits = PullRequestCommits::new(&repository, &pull);
        view.pull_request = Some(PullRequestPage {
            _open_page: forge.update(cx, |forge, _| forge.page_opened()),
            forge,
            wanted_commits: commits.clone(),
            incoming_commits: commits.clone(),
            commits,
            worktree,
            sign_in,
            asking: false,
            _reading: Task::ready(()),
            overview: Overview::new(pull),
            stack: Stack::default(),
            replying: Replying::default(),
            reviewing: Reviewing::default(),
            merging: Merging::default(),
        });
        cx.subscribe_self(|this, event: &ReadingEvent, cx| match event {
            ReadingEvent::ReadAgain => this.read_itself(cx),
            ReadingEvent::Shown(document) => {
                if let Some(pull_request) = &this.pull_request {
                    this.projects.update(cx, |projects, cx| {
                        projects.analyze(&pull_request.worktree, document, cx)
                    });
                }
            }
            _ => {}
        })
        .detach();
        view.read_itself(cx);
        view
    }

    pub(super) fn is_pull_request(&self) -> bool {
        self.pull_request.is_some()
    }

    fn read_itself(&mut self, cx: &mut Context<Self>) {
        self.wait_again(cx);
        self.start_reading(cx);
    }

    /// Asks the forge and Git at once, or only Git when the forge has answered. Does nothing while
    /// the forge is being asked.
    fn start_reading(&mut self, cx: &mut Context<Self>) {
        let opening = self.is_opening();
        let Some(pull_request) = self
            .pull_request
            .as_mut()
            .filter(|pull_request| !pull_request.asking)
        else {
            return;
        };
        pull_request.asking = opening;
        let asking = opening.then(|| pull_request.forge.update(cx, |forge, cx| forge.read(cx)));
        let mut comparing = pull_request.compare(&self.projects, cx);
        pull_request._reading = cx.spawn(async move |this, cx| {
            if let Some(asking) = asking {
                let answer = asking.await;
                let opened = this.update(cx, |this, cx| {
                    if let Some(pull_request) = &mut this.pull_request {
                        pull_request.asking = false;
                    }
                    match answer {
                        Ok(()) => {
                            this.wait_again(cx);
                            if let Some(newer) = this.opened(cx) {
                                comparing = newer;
                            }
                            true
                        }
                        Err(error) => {
                            this.failed(error, cx);
                            false
                        }
                    }
                });
                if !opened.unwrap_or(false) {
                    return;
                }
            }
            let compared = comparing.task.await;
            this.update(cx, |this, cx| match compared {
                Ok(comparison) => this.read_compared(comparing.commits, comparison, cx),
                Err(error) => this.failed(error, cx),
            })
            .ok();
        });
    }

    fn failed(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        self.tried_again(true, cx);
        // Files that are on the page stay.
        if !matches!(self.loading, Loading::Done { .. }) {
            self.loading = Loading::Failed(error.into());
        }
        cx.notify();
    }

    /// Why it couldn't be read, while nothing but what the list knows of it is here.
    pub fn unread(&self) -> Option<&Unread> {
        match &self.loading {
            Loading::Failed(why) => Some(why),
            _ => None,
        }
    }

    /// Call it when someone comes back to the pull request, to read what was said and pushed since.
    ///
    /// If GitHub refused to show the pull request before, but may allow it by now, this tries again.
    /// The reason it refused stays on the page until GitHub answers, since the person didn't ask to
    /// try again.
    pub fn catch_up(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        match (self.unread(), &self.pull_request) {
            (Some(Unread::Problem(problem)), _) if problem.may_be_over(now) => {
                self.start_reading(cx)
            }
            (None, Some(pull_request)) if !self.is_opening() => {
                (pull_request.forge).update(cx, |forge, cx| forge.catch_up(now, cx));
            }
            _ => {}
        }
    }

    /// Draws why it couldn't be read again, since what that depends on changed.
    pub fn explain_again(&mut self, cx: &mut Context<Self>) {
        if self.unread().is_some()
            && let Some(overview) = self.overview_mut()
        {
            overview.measure_again();
            cx.notify();
        }
    }

    /// Shows everything about it. When commits were pushed since the list was read, this compares
    /// those instead.
    fn opened(&mut self, cx: &mut Context<Self>) -> Option<Comparing> {
        let forge = self.pull_request.as_ref()?.forge.read(cx);
        let full = forge.known().full()?.clone();
        let commits = PullRequestCommits::new(forge.repository(), &full.pull);
        self.show_overview(full, cx);
        let pull_request = self.pull_request.as_mut()?;
        (commits != pull_request.wanted_commits).then(|| {
            pull_request.wanted_commits = commits;
            pull_request.compare(&self.projects, cx)
        })
    }

    /// Shows the files of the newest commits. The files on the page stay until the new ones are read.
    pub(super) fn show_commits(&mut self, cx: &mut Context<Self>) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let forge = pull_request.forge.read(cx);
        pull_request.wanted_commits =
            PullRequestCommits::new(forge.repository(), forge.known().pull());
        self.close_forms(cx);
        self.try_again(cx);
    }

    /// Call it when the files of [`PullRequestPage::incoming_commits`] go on the page.
    pub(super) fn incoming_commits_shown(&mut self, cx: &mut Context<Self>) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let incoming = &pull_request.incoming_commits;
        if pull_request.commits != *incoming {
            pull_request.commits.clone_from(incoming);
            (pull_request.forge).update(cx, |forge, cx| forge.forget_newer_commits(cx));
        }
    }

    /// The newest commit the person can have seen: the one of the files on the page, or of what's said
    /// about it while those aren't here.
    pub(super) fn seen_commit(&self) -> Option<&str> {
        let pull_request = self.pull_request.as_ref()?;
        let seen = match self.loading {
            Loading::Done { .. } => &pull_request.commits,
            _ => &pull_request.wanted_commits,
        };
        Some(&seen.head)
    }

    pub(super) fn show_overview(&mut self, full: Rc<PullRequest>, cx: &mut Context<Self>) {
        if let Subject::PullRequest { title, .. } = &mut self.subject {
            *title = full.pull.title.to_string();
        }
        let issues = self.comments.issues.as_deref().unwrap_or_default();
        if let Some(PullRequestPage {
            overview, stack, ..
        }) = &mut self.pull_request
        {
            stack.read(&full.stack);
            overview.show(full, issues, cx);
        }
        cx.notify();
    }

    /// Shows what's new about the pull request, whether this window or another one read it. The files
    /// stay those of the commits on the page, until [`Self::show_commits`].
    pub(super) fn show_newer(&mut self, cx: &mut Context<Self>) {
        // Until the files are here, there's no code to put the threads in.
        let done = matches!(self.loading, Loading::Done { .. });
        let Some(pull_request) = &self.pull_request else {
            return;
        };
        let newest = pull_request.forge.read(cx).known().full();
        let shown = pull_request.overview.known.full();
        let Some((newest, shown)) = newest.zip(shown) else {
            return;
        };
        if !Rc::ptr_eq(newest, shown) {
            self.show_overview(newest.clone(), cx);
            if done {
                self.show_threads(cx);
            }
        }
    }

    /// Puts the threads of the overview in the code. The ones there stay open or folded. Once the
    /// forge has newer commits they stay on their lines too, and the rest are left out, since
    /// theirs are lines of those commits.
    pub(super) fn show_threads(&mut self, cx: &App) {
        let Some(pull_request) = &self.pull_request else {
            return;
        };
        let Some(full) = pull_request.overview.known.full().cloned() else {
            return;
        };
        let same_commits = full.pull.head_commit == pull_request.commits.head;
        let ids = full
            .threads
            .iter()
            .filter_map(|thread| thread.on_forge.as_ref());
        let ids: HashSet<_> = ids.map(|on_forge| &on_forge.id).collect();
        let mut changed = self.comments.remove_threads(|id| !ids.contains(id));
        for thread in &full.threads {
            let on_forge = thread.on_forge.as_ref();
            let known = on_forge.and_then(|it| self.comments.on_forge(&it.id));
            let mut thread = thread.clone();
            if let Some(known) = known.filter(|_| !same_commits) {
                thread.path.clone_from(&known.thread.path);
                thread.place.clone_from(&known.thread.place);
            }
            let known = known.map(|known| {
                // A new commit can bring back the file that the thread is on. The thread is still the
                // same, but it has to go on that file now.
                let is_back = known.file.is_none() && self.file_at(&thread.path).is_some();
                (known.id, !is_back && known.thread == thread)
            });
            if known.map_or(!same_commits, |(_, same)| same) {
                continue;
            }
            let file = self.reveal_thread(&thread, cx);
            match known {
                Some((id, _)) => self.comments.update_thread(id, file, thread),
                None => self.comments.add_thread(file, thread),
            }
            changed = true;
        }
        if changed {
            self.lay_out_in_place();
        }
    }

    fn read_compared(
        &mut self,
        commits: PullRequestCommits,
        comparison: Comparison,
        cx: &mut Context<Self>,
    ) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        pull_request.incoming_commits = commits;
        let Comparison { source, files } = comparison;
        let paths = files.iter().map(|file| file.path.clone());
        let openings = self.projects.update(cx, |projects, cx| {
            projects.open_files(&pull_request.worktree, &source, paths, cx)
        });
        if let Subject::PullRequest { source: known, .. } = &mut self.subject {
            *known = Some(source);
        }
        self.read(files.into_iter().zip(openings).collect(), cx);
    }
}

#[cfg(test)]
pub(super) mod tests;
