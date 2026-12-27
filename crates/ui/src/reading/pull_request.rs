//! A pull request that reads itself: its files from Git, and what was said about it from its forge.

use std::{path::PathBuf, time::SystemTime};

use anyhow::Result;
use gpui::{App, Context, Entity, Task};
use model::{
    Comparison, ForgeRepository, FullPullRequest, Projects, PullRequest, PullRequestCommits,
    ReviewThread, Unread, UnsentComment,
};

use super::{ReadingEvent, ReadingView, Subject, loading::Loading, overview::Overview};
use crate::sign_in::SignIn;

/// Asks the forge for everything about it.
type Ask = Box<dyn Fn(&mut App) -> Task<Result<FullPullRequest>>>;

pub(super) struct Reader {
    ask: Ask,
    pub repository: ForgeRepository,
    /// A worktree of the repository it's open in.
    worktree: PathBuf,
    commits: PullRequestCommits,
    pub sign_in: Entity<SignIn>,
    /// These go on the page once its files are there.
    awaited: Vec<ReviewThread>,
    /// Your own from when it was open before, until its files are there.
    pub unsent: Vec<UnsentComment>,
    _reading: Task<()>,
}

impl Reader {
    fn compare(&self, projects: &Entity<Projects>, cx: &mut App) -> Task<Result<Comparison>> {
        projects.update(cx, |projects, cx| {
            projects.compare(&self.worktree, self.commits.clone(), cx)
        })
    }
}

impl ReadingView {
    /// Shows what the list knows of it, `pull`, until `ask` has the rest. Reads the files in
    /// `worktree`, downloading them first when its repository lacks them.
    pub fn pull_request(
        pull: PullRequest,
        ask: impl Fn(&mut App) -> Task<Result<FullPullRequest>> + 'static,
        repository: ForgeRepository,
        worktree: PathBuf,
        projects: Entity<Projects>,
        sign_in: Entity<SignIn>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subject = Subject::PullRequest {
            number: pull.number,
            title: pull.title.to_string(),
            source: None,
        };
        let mut view = Self::still_reading(subject, projects, cx);
        // One that's a pull request goes on to its page.
        let issues = format!("https://{}/{}/issues/", repository.host, repository.path);
        view.comments.issues = Some(issues);
        cx.observe(&sign_in, |this, _, cx| this.explain_again(cx))
            .detach();
        let unsent = view.projects.update(cx, |projects, _| {
            projects.take_unsent(&repository, pull.number)
        });
        view.reader = Some(Reader {
            ask: Box::new(ask),
            commits: PullRequestCommits::new(&repository, &pull),
            repository,
            worktree,
            sign_in,
            awaited: Vec::new(),
            unsent,
            _reading: Task::ready(()),
        });
        view.overview = Some(Overview::opening(pull, cx));
        cx.subscribe_self(|this, event: &ReadingEvent, cx| match event {
            ReadingEvent::ReadAgain => this.read_itself(cx),
            ReadingEvent::Shown(document) => {
                if let Some(reader) = &this.reader {
                    this.projects.update(cx, |projects, cx| {
                        projects.analyze(&reader.worktree, document, cx)
                    });
                }
            }
            _ => {}
        })
        .detach();
        cx.on_release(Self::keep_unsent).detach();
        view.read_itself(cx);
        view
    }

    /// Asks the forge and Git at once, or only Git when the forge has answered.
    fn read_itself(&mut self, cx: &mut Context<Self>) {
        self.wait_again(cx);
        let opening = self.is_opening();
        let Some(reader) = &mut self.reader else {
            return;
        };
        let asking = opening.then(|| (reader.ask)(cx));
        let mut comparing = reader.compare(&self.projects, cx);
        reader._reading = cx.spawn(async move |this, cx| {
            if let Some(asking) = asking {
                let answer = asking.await;
                let opened = this.update(cx, |this, cx| match answer {
                    Ok(full) => {
                        if let Some(newer) = this.opened(full, cx) {
                            comparing = newer;
                        }
                        true
                    }
                    Err(error) => {
                        this.failed(error, cx);
                        false
                    }
                });
                if !opened.unwrap_or(false) {
                    return;
                }
            }
            let compared = comparing.await;
            this.update(cx, |this, cx| match compared {
                Ok(comparison) => this.read_compared(comparison, cx),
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

    /// Reads it again if the forge refused and may not anymore, for when someone comes back to it.
    pub fn read_if_unread(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        if let Some(Unread::Problem(problem)) = self.unread()
            && problem.may_be_over(now)
        {
            self.read_itself(cx);
        }
    }

    /// Draws why it couldn't be read again, since what that depends on changed.
    pub fn explain_again(&mut self, cx: &mut Context<Self>) {
        if self.unread().is_some()
            && let Some(overview) = &mut self.overview
        {
            overview.measure_again();
            cx.notify();
        }
    }

    /// Shows everything about it. When commits were pushed since the list was read, this compares
    /// those instead.
    pub(super) fn opened(
        &mut self,
        full: FullPullRequest,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<Comparison>>> {
        if let Subject::PullRequest { title, .. } = &mut self.subject {
            *title = full.pull.title.to_string();
        }
        let issues = self.comments.issues.as_deref().unwrap_or_default();
        self.overview = Some(Overview::new(&full, issues, cx));
        cx.notify();
        let reader = self.reader.as_mut()?;
        reader.awaited = full.threads;
        let commits = PullRequestCommits::new(&reader.repository, &full.pull);
        (commits != reader.commits).then(|| {
            reader.commits = commits;
            reader.compare(&self.projects, cx)
        })
    }

    fn read_compared(&mut self, comparison: Comparison, cx: &mut Context<Self>) {
        let Some(reader) = &self.reader else {
            return;
        };
        let Comparison { source, files } = comparison;
        let paths = files.iter().map(|file| file.path.clone());
        let openings = self.projects.update(cx, |projects, cx| {
            projects.open_files(&reader.worktree, &source, paths, cx)
        });
        if let Subject::PullRequest { source: known, .. } = &mut self.subject {
            *known = Some(source);
        }
        self.read(files.into_iter().zip(openings).collect(), cx);
    }

    pub(super) fn add_awaited_threads(&mut self, cx: &mut Context<Self>) {
        let reader = self.reader.as_mut();
        let awaited = reader.map(|it| std::mem::take(&mut it.awaited));
        if let Some(threads) = awaited.filter(|threads| !threads.is_empty()) {
            self.add_threads(threads, cx);
        }
    }
}

#[cfg(test)]
mod tests;
