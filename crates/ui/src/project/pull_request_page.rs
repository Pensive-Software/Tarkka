//! The project's pull requests in its view: the list its remotes lead to, and when that's read
//! again.

use std::{
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime},
};

use gpui::{AppContext as _, Context, Entity, SharedString, Subscription, Task, Window};
use model::{ForgeProblem, PullRequestList, PullRequestLists, Unread};

use super::{
    Panel, ProjectView, open_pull_request::OpenPullRequest, shown_worktree::ShownWorktree,
};
use crate::{
    pull_requests::{self, FiltersPanel, Finder, Page},
    sign_in::{Ask, SignIn, StepEnded},
    view_callback_with,
};

const MINUTE: Duration = Duration::from_secs(60);

pub(super) struct PullRequestPage {
    pub finder: Entity<Finder>,
    pub filters: Entity<FiltersPanel>,
    pub page: Entity<Page>,
    pub sign_in: Entity<SignIn>,
    /// In place of the page, with the filters away.
    pub open: Option<OpenPullRequest>,
    /// Until the forge's limit ends.
    waiting: Option<Waiting>,
    /// `None` when they couldn't be read, so they're read again the next time the changes are.
    pub committed: Option<Committed>,
    _following: [Subscription; 4],
}

/// What the branch's own commits change.
pub(super) struct Committed {
    commits: Vec<SharedString>,
    /// `None` until they're read.
    pub files: Option<HashSet<PathBuf>>,
    pub _reading: Task<()>,
}

struct Waiting {
    until: SystemTime,
    _task: Task<()>,
}

impl ProjectView {
    /// Shows the page, reading the list when it's old, or answers that it can't without a forge.
    pub(super) fn show_pull_requests(&mut self, cx: &mut Context<Self>) {
        let Some(list) = listed(&self.worktree, cx) else {
            let answer = Panel::PullRequests;
            (self.rail).update(cx, |rail, cx| rail.answer_unwired(answer, cx));
            return;
        };
        match &self.pull_requests {
            Some(shown) => (shown.finder).update(cx, |finder, cx| finder.set_list(list, cx)),
            None => {
                let project = self.worktree.project;
                let finder = cx.new(|cx| Finder::new(list, Some(project), cx));
                self.make_pull_requests(finder, cx);
            }
        }
        (self.rail).update(cx, |rail, cx| rail.show(Panel::PullRequests, cx));
        self.catch_up_pull_requests(cx);
        cx.notify();
    }

    /// Reads the list of pull requests and the open one again, if they're on screen and it's been a
    /// while since they were read.
    pub(super) fn catch_up_pull_requests(&self, cx: &mut Context<Self>) {
        if self.panel(cx) == Panel::PullRequests
            && let Some(shown) = &self.pull_requests
        {
            let list = shown.finder.read(cx).list().clone();
            let now = self.worktree.projects.read(cx).now();
            list.update(cx, |list, cx| list.read_if_old(now, cx));
            if let Some(open) = &shown.open {
                open.view.update(cx, |view, cx| view.catch_up(now, cx));
            }
        }
    }

    /// Reads the list again if the forge refused it, which a sign-in that ended can change.
    fn read_refused_list(&self, cx: &mut Context<Self>) {
        let Some(shown) = &self.pull_requests else {
            return;
        };
        let list = shown.finder.read(cx).list().clone();
        let now = self.worktree.projects.read(cx).now();
        list.update(cx, |list, cx| {
            if let Some(Unread::Problem(_)) = list.unread() {
                list.read(now, cx);
            }
        });
    }

    pub(super) fn make_pull_requests(&mut self, finder: Entity<Finder>, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.clone();
        let ask = Rc::new(view_callback_with(cx, Self::follow_sign_in));
        let ways = finder.read(cx).list().read(cx).sign_in();
        let sign_in = cx.new(|_| SignIn::new(ask, ways));
        let open = Rc::new(view_callback_with(cx, Self::open_pull_request));
        let (filters, page) =
            pull_requests::views(finder.clone(), projects.clone(), sign_in.clone(), open, cx);
        let beside = Some(filters.clone().into());
        (self.rail).update(cx, |rail, cx| rail.set_filters(beside, cx));
        let following = [
            cx.observe(&projects, |view, _, cx| view.follow_remotes(cx)),
            cx.observe(&self.worktree.state, |view, _, cx| view.follow_branch(cx)),
            cx.observe(&finder, |view, _, cx| {
                view.follow_limit(cx);
                view.name_way_back(cx);
            }),
            cx.subscribe(&sign_in, |view, _, _: &StepEnded, cx| {
                view.read_refused_list(cx)
            }),
        ];
        self.pull_requests = Some(PullRequestPage {
            finder,
            filters,
            page,
            sign_in,
            open: None,
            waiting: None,
            committed: None,
            _following: following,
        });
        self.follow_branch(cx);
        self.follow_limit(cx);
    }

    /// The terminal is in the main view, so running or showing one leaves the page.
    pub(super) fn follow_sign_in(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &self.pull_requests else {
            return;
        };
        let sign_in = shown.sign_in.clone();
        match ask {
            Ask::Run(step) => {
                self.show_panel(Panel::Files, cx);
                (self.main_view).update(cx, |main_view, cx| {
                    main_view.run_step(step, &sign_in, window, cx)
                });
            }
            Ask::ShowTerminal => {
                if let Some(terminal) = sign_in.read(cx).terminal().cloned() {
                    self.show_panel(Panel::Files, cx);
                    self.reopen_terminal(terminal, window, cx);
                }
            }
            Ask::GoBack => {
                self.show_panel(Panel::PullRequests, cx);
                window.focus(&self.focus_handle, cx);
            }
        }
    }

    /// Counts down on the page while the forge takes no more requests, then reads it again.
    pub(super) fn follow_limit(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.pull_requests else {
            return;
        };
        let list = shown.finder.read(cx).list().read(cx).unread();
        let open = shown.open.as_ref();
        let open = open.and_then(|open| open.view.read(cx).unread());
        let limits = [list, open].into_iter().flatten();
        let until = limits.filter_map(|unread| match unread {
            Unread::Problem(ForgeProblem::RateLimited { until, .. }) => Some(*until),
            _ => None,
        });
        let until = until.min();
        if shown.waiting.as_ref().map(|waiting| waiting.until) == until {
            return;
        }
        shown.waiting = until.map(|until| Waiting {
            until,
            _task: cx.spawn(async move |view, cx| {
                while let Ok(next) = view.update(cx, |view, cx| view.next_minute(until, cx)) {
                    cx.background_executor().timer(next).await;
                    let passed = view.update(cx, |view, cx| {
                        if let Some(shown) = &view.pull_requests {
                            shown.page.update(cx, |_, cx| cx.notify());
                            if let Some(open) = &shown.open {
                                open.view.update(cx, |view, cx| view.explain_again(cx));
                            }
                        }
                        view.catch_up_pull_requests(cx);
                    });
                    if passed.is_err() {
                        return;
                    }
                }
            }),
        });
    }

    /// How long the minutes left until then stay the same. Once it has passed it's a minute, so a
    /// forge that still refuses is asked no more often.
    fn next_minute(&self, until: SystemTime, cx: &Context<Self>) -> Duration {
        let now = self.worktree.projects.read(cx).now();
        let left = until.duration_since(now).unwrap_or_default();
        let part = Duration::from_nanos((left.as_nanos() % MINUTE.as_nanos()) as u64);
        if part.is_zero() { MINUTE } else { part }
    }

    /// Adding a remote can lead to another list.
    fn follow_remotes(&mut self, cx: &mut Context<Self>) {
        let (Some(shown), Some(list)) = (&self.pull_requests, listed(&self.worktree, cx)) else {
            return;
        };
        if *shown.finder.read(cx).list() != list {
            (shown.finder).update(cx, |finder, cx| finder.set_list(list, cx));
            self.catch_up_pull_requests(cx);
        }
    }

    /// Finds pull requests by the files changed since the base, committed or not. A merge's are
    /// other people's. What it found stays until the files of new commits are read.
    pub(super) fn follow_branch(&mut self, cx: &mut Context<Self>) {
        let state = self.worktree.state.read(cx);
        let (Some(shown), Some(changes)) = (&mut self.pull_requests, state.changes()) else {
            return;
        };
        let commits = changes.commits.iter().filter(|commit| !commit.merge);
        let commits: Vec<_> = commits.map(|commit| commit.sha.clone()).collect();
        let known = shown.committed.as_ref();
        if let Some(committed) = known.filter(|committed| committed.commits == commits) {
            if let Some(files) = &committed.files {
                let uncommitted = changes.uncommitted.iter().map(|file| &file.path);
                let files = files.iter().chain(uncommitted).cloned().collect();
                (shown.finder).update(cx, |finder, cx| finder.set_branch_files(files, cx));
            }
            return;
        }
        let read = self.worktree.projects.update(cx, |projects, cx| {
            projects.changed_paths(&self.worktree.path, commits.clone(), cx)
        });
        let _reading = cx.spawn(async move |view, cx| {
            let files = read.await.ok();
            view.update(cx, |view, cx| view.committed_read(files, cx))
                .ok();
        });
        shown.committed = Some(Committed {
            commits,
            files: None,
            _reading,
        });
    }

    fn committed_read(&mut self, files: Option<HashSet<PathBuf>>, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.pull_requests else {
            return;
        };
        if files.is_none() {
            // What it found by the files of other commits may be for another branch.
            shown.committed = None;
            let changes = self.worktree.changes(cx);
            let files = changes.uncommitted.iter().map(|file| file.path.clone());
            let files = files.collect();
            return (shown.finder).update(cx, |finder, cx| finder.set_branch_files(files, cx));
        }
        if let Some(committed) = &mut shown.committed {
            committed.files = files;
        }
        self.follow_branch(cx);
    }
}

fn listed(
    worktree: &ShownWorktree,
    cx: &mut Context<ProjectView>,
) -> Option<Entity<PullRequestList>> {
    let project = worktree.projects.read(cx).project(worktree.project)?;
    let remotes = project.repository.identity.remotes.clone();
    let lists = PullRequestLists::global(cx);
    lists.update(cx, |lists, cx| lists.of(&remotes, cx))
}
