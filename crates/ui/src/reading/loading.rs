//! The page before its files are read, and in place of them when none could be.

use components::PanelMessage;
use gpui::{AnyElement, Context, IntoElement, SharedString, Styled, Window, div, prelude::*};
use model::{FileChange, Load, Opened};
use theme::{ActiveTheme, Typeset};

use super::{ReadFile, ReadingEvent, ReadingView, Subject, autosave::SavedPage, noted_bounds};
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
    /// A page whose files [`Self::read`] is about to be told.
    pub fn still_reading(subject: Subject, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(subject, Vec::new(), Vec::new(), cx);
        view.wait(cx);
        view
    }

    /// Leaves the page blank, and shows a spinner once that has lasted.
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

    /// Shows `files` once all of them are read, unless it's told to read others before then. The
    /// ones on the page stay until they are.
    pub fn read(
        &mut self,
        files: Vec<(FileChange, impl Future<Output = Load<Opened>> + 'static)>,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.loading, Loading::Failed(_)) {
            self.wait(cx);
        }
        let saved = self.read_saved(cx);
        self.incoming = Some(cx.spawn(async move |this, cx| {
            let mut read = Vec::with_capacity(files.len());
            for (change, opening) in files {
                read.push(ReadFile::new(change, opening.await));
            }
            // Nothing is saved when that fails, which leaves what's there alone.
            let saved = match saved {
                Some(saved) => saved.await.map(Option::unwrap_or_default).ok(),
                None => None,
            };
            let saved = match saved {
                Some(saved) => Some(SavedPage::new(saved, &read, cx).await),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.incoming = None;
                this.saved = saved;
                this.arrived(read, cx)
            })
            .ok();
        }));
    }

    /// Shows the files, or why none of the first ones could be read.
    pub(super) fn arrived(&mut self, files: Vec<ReadFile>, cx: &mut Context<Self>) {
        if !matches!(self.loading, Loading::Done { .. }) {
            let all_failed = files.iter().all(|file| file.failed.is_some());
            let why = files.first().and_then(|file| file.failed.clone());
            if let Some(why) = why.filter(|_| all_failed) {
                self.loading = Loading::Failed(why);
                return cx.notify();
            }
            let after_spinner = self.loading == Loading::Slow;
            self.loading = Loading::Done { after_spinner };
        }
        match self.saved.take() {
            Some(saved) => self.restore(saved, files, cx),
            None => self.set_files(files, cx),
        }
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
                        cx.emit(ReadingEvent::ReadAgain)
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
