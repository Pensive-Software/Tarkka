//! The page before its files are read, and in place of them when none could be.

use components::{PanelMessage, ProblemCard, Spinner};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, SharedString, Styled, Window, div,
    prelude::*,
};
use model::{Desktop, FileChange, Load, Opened, Projects, Unread};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ReadFile, ReadingEvent, ReadingView, Subject, noted_bounds};
use crate::{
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

    /// Shows a spinner once it's been blank for a while.
    fn wait(&mut self, cx: &mut Context<Self>) {
        self.loading = Loading::Waiting;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if this.loading == Loading::Waiting {
                    this.loading = Loading::Slow;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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
        self.set_files(files, cx);
        self.add_awaited_threads(cx);
        self.restore_unsent(cx);
    }

    /// `None` once there are files to show, or an overview over where they'll be.
    pub(super) fn instead_of_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.overview.is_some() {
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
            Loading::Failed(why) => instead.child(failed(why, cx)),
            Loading::Done { .. } if self.files.is_empty() => instead
                .items_center()
                .justify_center()
                .typeset(cx.density().body)
                .text_color(cx.theme().colors.text_muted)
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
                    .flex()
                    .items_center()
                    .gap(dp(9.))
                    .pt(dp(6.))
                    .text_color(cx.theme().colors.text_muted)
                    .child(Spinner::new("opening").size(IconSize::Medium))
                    .child("Reading the pull request")
                    .into_any_element(),
            ),
            Loading::Failed(why) => {
                let card = self.unopened(why, narrow, cx).narrow(narrow);
                Some(card.into_any_element())
            }
        }
    }

    /// Says why a pull request couldn't be opened, as the list says it for itself.
    fn unopened(&self, why: &Unread, narrow: bool, cx: &Context<Self>) -> ProblemCard {
        let (Unread::Problem(problem), Some(reader)) = (why, &self.reader) else {
            return ProblemCard::new("unopened", "Couldn't read the pull request")
                .error(said(why, cx))
                .on_retry(read_again(cx));
        };
        let sign_in = reader.sign_in.read(cx);
        let now = self.projects.read(cx).now();
        let card = sign_in.card(
            "the pull request",
            problem,
            Some(&reader.repository),
            now,
            narrow,
            cx,
        );
        match can_try_again(problem) {
            true => card.on_retry(read_again(cx)),
            false => card,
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

fn failed(why: &Unread, cx: &Context<ReadingView>) -> PanelMessage {
    let title = "Couldn't read these changes";
    PanelMessage::failed("reading-failed", title, said(why, cx)).on_retry(read_again(cx))
}

fn said(why: &Unread, cx: &App) -> SharedString {
    match why {
        Unread::Failed(why) => Desktop::global(cx).shown_in(why),
        Unread::Problem(problem) => problem.to_string().into(),
        Unread::NotOnForge => "It isn't on GitHub".into(),
    }
}

fn read_again(cx: &Context<ReadingView>) -> impl Fn(&mut Window, &mut App) + 'static {
    view_callback(cx, |_: &mut ReadingView, _, cx| {
        cx.emit(ReadingEvent::ReadAgain)
    })
}

#[cfg(test)]
mod tests;
