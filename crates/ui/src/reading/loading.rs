//! The page before its files are read, and in place of them when none could be.

use components::PanelMessage;
use gpui::{AnyElement, Context, IntoElement, SharedString, Styled, Window, div, prelude::*};
use model::ReviewThread;
use theme::{ActiveTheme, Typeset};

use super::{ReadFile, ReadingEvent, ReadingView, Subject, noted_bounds};
use crate::{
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
    Failed(SharedString),
    /// They're here, and fade in after a spinner.
    Done {
        after_spinner: bool,
    },
}

impl ReadingView {
    /// A page whose files are still being read. [`Self::loaded`] or [`Self::failed`] ends the
    /// wait.
    pub fn still_reading(subject: Subject, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(subject, Vec::new(), Vec::new(), cx);
        view.loading = Loading::Waiting;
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
        view
    }

    /// Shows the files, now that they're read. Later on, [`Self::replace_file`] takes one that was
    /// read again and keeps what's been done on the page.
    pub fn loaded(
        &mut self,
        files: Vec<ReadFile>,
        threads: Vec<ReviewThread>,
        cx: &mut Context<Self>,
    ) {
        let after_spinner = self.loading == Loading::Slow;
        // Files listed beside the view keep the order they have there.
        let build = match self.listed_beside {
            true => Self::in_order,
            false => Self::new,
        };
        *self = Self {
            loading: Loading::Done { after_spinner },
            listed_beside: self.listed_beside,
            focus_handle: self.focus_handle.clone(),
            #[cfg(feature = "mocks")]
            then: self.then.take(),
            ..build(self.subject.clone(), files, threads, cx)
        };
        cx.notify();
    }

    /// Shows why none of the files could be read.
    pub fn failed(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.loading = Loading::Failed(why.into());
        cx.notify();
    }

    /// Whether they were read and there are none.
    pub(super) fn has_no_files(&self) -> bool {
        matches!(self.loading, Loading::Done { .. }) && self.files.is_empty()
    }

    /// What shows in place of the files until they're here, or when there are none.
    pub(super) fn instead_of_files(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let instead = div().flex().flex_1().min_h_0();
        let instead = match &self.loading {
            Loading::Waiting => instead,
            Loading::Slow => instead.child(spinner("reading-spinner")),
            Loading::Failed(why) => instead.child(
                PanelMessage::failed("reading-failed", "Couldn't read these changes", why.clone())
                    .on_retry(view_callback(cx, |_: &mut Self, _, cx| {
                        cx.emit(ReadingEvent::ReadAllAgain)
                    })),
            ),
            Loading::Done { .. } if self.files.is_empty() => instead
                .items_center()
                .justify_center()
                .typeset(cx.density().body)
                .text_color(cx.theme().colors.text_muted)
                .child("No files changed")
                // The comments you wrote before their files went.
                .relative()
                .child(noted_bounds(&self.bounds))
                .children(self.comments_panel(window, cx)),
            Loading::Done { .. } => return None,
        };
        Some(instead.into_any_element())
    }

    /// `files`, or something said about them, fading in if they took long enough for a spinner.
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

#[cfg(test)]
mod tests;
