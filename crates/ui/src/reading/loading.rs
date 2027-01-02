//! The page before its files are read, and in place of them when none could be.

use components::{LoadingLine, PanelMessage, Problem};
use gpui::{AnyElement, App, Context, Div, Entity, IntoElement, Styled, Window, div, prelude::*};
use model::{CommitChanges, FileChange, Load, Opened, Projects, Unread};
use theme::{ActiveTheme, Typeset};

use super::{ReadFile, ReadingEvent, ReadingView, Subject, noted_bounds};
use crate::{
    change_after, read_error,
    sign_in::can_try_again,
    slow_load::{SLOW, fade_in, spinner},
    view_callback,
};

/// How far reading the files has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Loading {
    /// Started just now, so the page is blank.
    Waiting,
    /// Long enough ago for a spinner.
    Slow,
    Failed(Unread),
    /// They're here, and fade in after a spinner.
    Done {
        after_spinner: bool,
    },
}

impl ReadingView {
    /// Its files come from [`Self::read`].
    pub fn still_reading(
        subject: Subject,
        projects: Entity<Projects>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(subject, Vec::new(), Vec::new(), projects, cx);
        view.wait(cx);
        view
    }

    /// Whether it's yet to be told what to read.
    pub fn is_untold(&self) -> bool {
        matches!(self.loading, Loading::Waiting | Loading::Slow) && self.incoming.is_none()
    }

    /// Shows a spinner once it's been blank for a while.
    fn wait(&mut self, cx: &mut Context<Self>) {
        self.loading = Loading::Waiting;
        let slow = |this: &mut Self| {
            if this.loading == Loading::Waiting {
                this.loading = Loading::Slow;
            }
        };
        self.slow = change_after(SLOW, slow, cx);
        cx.notify();
    }

    /// Leaves out why it failed while it's tried again.
    pub(super) fn wait_again(&mut self, cx: &mut Context<Self>) {
        if matches!(self.loading, Loading::Failed(_)) {
            self.wait(cx);
        }
    }

    /// Shows `files` once all of them are read, unless it's told to read others before then. The
    /// ones on the page stay until they are.
    pub fn read(
        &mut self,
        files: Vec<(FileChange, impl Future<Output = Load<Opened>> + 'static)>,
        cx: &mut Context<Self>,
    ) {
        self.wait_again(cx);
        self.incoming = Some(cx.spawn(async move |this, cx| {
            let mut read = Vec::with_capacity(files.len());
            for (change, opening) in files {
                read.push(ReadFile::new(change, opening.await));
            }
            this.update(cx, |this, cx| {
                this.incoming = None;
                this.arrived(read, cx)
            })
            .ok();
        }));
    }

    /// Waits for Git to say what the commit changes and is called, then for its files, which `open`
    /// opens. The files on the page stay until then.
    pub fn read_commit<O: Future<Output = Load<Opened>> + 'static>(
        &mut self,
        commit: impl Future<Output = Load<CommitChanges>> + 'static,
        open: impl FnOnce(&[FileChange], &mut App) -> Vec<O> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.wait_again(cx);
        self.incoming = Some(cx.spawn(async move |this, cx| {
            let commit = commit.await;
            this.update(cx, |this, cx| {
                let CommitChanges { title, files, .. } = match commit {
                    Load::Ready(commit) => commit,
                    Load::Failed(why) => return this.failed(Unread::Failed(why), cx),
                    Load::Loading => return,
                };
                if let Subject::Commit { title: known, .. } = &mut this.subject {
                    *known = title.to_string();
                }
                let openings = open(&files, cx);
                this.read(files.iter().cloned().zip(openings).collect(), cx);
            })
            .ok();
        }));
    }

    pub(super) fn failed(&mut self, why: Unread, cx: &mut Context<Self>) {
        self.tried_again(true, cx);
        // Files that are on the page stay.
        if !matches!(self.loading, Loading::Done { .. }) {
            self.loading = Loading::Failed(why);
        }
        cx.notify();
    }

    /// Says why instead when none of the first files could be read.
    pub(super) fn arrived(&mut self, files: Vec<ReadFile>, cx: &mut Context<Self>) {
        self.tried_again(files.iter().any(|file| file.failed.is_some()), cx);
        if !matches!(self.loading, Loading::Done { .. }) {
            let all_failed = files.iter().all(|file| file.failed.is_some());
            let why = files.first().and_then(|file| file.failed.clone());
            if let Some(why) = why.filter(|_| all_failed) {
                self.loading = Loading::Failed(Unread::Failed(why));
                return cx.notify();
            }
            let after_spinner = self.loading == Loading::Slow;
            self.loading = Loading::Done { after_spinner };
        }
        self.incoming_commits_shown(cx);
        self.set_files(files, cx);
        self.show_threads(cx);
        self.show_newer(cx);
        self.show_pending(cx);
        self.show_replies(cx);
        self.restore_unsent(cx);
    }

    /// `None` once there are files to show, or an overview over where they'll be.
    pub(super) fn instead_of_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_pull_request() {
            return None;
        }
        let instead = self.instead_of_files(cx)?;
        let instead = match self.loading {
            Loading::Done { .. } => instead
                // The comments you wrote before their files went.
                .relative()
                .child(noted_bounds(&self.bounds))
                .children(self.comments_panel(window, cx))
                .children(self.dropped_toasts(cx)),
            _ => instead,
        };
        Some(instead.into_any_element())
    }

    /// `None` once there are files to show.
    pub(super) fn instead_of_files(&self, cx: &mut Context<Self>) -> Option<Div> {
        let instead = div().flex().flex_1().min_h_0();
        Some(match &self.loading {
            Loading::Waiting => instead,
            Loading::Slow => instead.child(spinner("reading-spinner")),
            Loading::Failed(why) => {
                let problem = failed("Couldn't read these changes", why, cx);
                instead.child(PanelMessage::problem("reading-failed", problem))
            }
            Loading::Done { .. } if self.files.is_empty() => instead
                .items_center()
                .justify_center()
                .typeset(cx.density().body)
                .text_color(cx.theme().colors.text_muted)
                .debug_selector(|| "no-files-changed".into())
                .child("No files changed"),
            Loading::Done { .. } => return None,
        })
    }

    /// What goes under a pull request's heading until the rest of it is here.
    pub(super) fn instead_of_opened(&self, narrow: bool, cx: &Context<Self>) -> Option<AnyElement> {
        match &self.loading {
            Loading::Waiting | Loading::Done { .. } => None,
            Loading::Slow => Some(
                div()
                    .debug_selector(|| "opening".into())
                    .child(LoadingLine::new("opening", "Reading the pull request"))
                    .into_any_element(),
            ),
            Loading::Failed(why) => {
                let problem = self.unopened(why, narrow, cx).narrow(narrow);
                Some(problem.into_any_element())
            }
        }
    }

    /// Says why a pull request couldn't be opened, as the list says it for itself.
    fn unopened(&self, why: &Unread, narrow: bool, cx: &Context<Self>) -> Problem {
        let (Unread::Problem(problem), Some(pull_request)) = (why, &self.pull_request) else {
            return failed("Couldn't read the pull request", why, cx);
        };
        let sign_in = pull_request.sign_in.read(cx);
        let now = self.projects.read(cx).now();
        let explained = sign_in.explain(
            "the pull request",
            problem,
            Some(pull_request.forge.read(cx).repository()),
            now,
            narrow,
            cx,
        );
        match can_try_again(problem) {
            true => explained.on_retry(read_again(cx)),
            false => explained,
        }
    }

    /// Fades `files` in if they took long enough for a spinner.
    pub(super) fn arriving<E: Styled + IntoElement + 'static>(
        &self,
        files: E,
        id: &'static str,
    ) -> AnyElement {
        match self.loading {
            Loading::Done {
                after_spinner: true,
            } => fade_in(files, id).into_any_element(),
            _ => files.into_any_element(),
        }
    }
}

fn failed(title: &'static str, why: &Unread, cx: &Context<ReadingView>) -> Problem {
    let id = "reading-problem";
    let problem = match why {
        Unread::Failed(why) => read_error::problem(id, title, why, cx),
        Unread::Problem(problem) => Problem::new(id, title).detail(problem.to_string()),
        Unread::NotOnForge => Problem::new(id, title).detail("It isn't on GitHub"),
    };
    problem.on_retry(read_again(cx))
}

fn read_again(cx: &Context<ReadingView>) -> impl Fn(&mut Window, &mut App) + 'static {
    view_callback(cx, |_: &mut ReadingView, _, cx| {
        cx.emit(ReadingEvent::ReadAgain)
    })
}

#[cfg(test)]
mod tests;
