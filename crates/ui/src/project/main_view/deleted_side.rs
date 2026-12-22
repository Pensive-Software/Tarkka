//! Settling a conflicted file that one side deleted, from the main view's header: where it was
//! deleted, then Keep, or Delete, which asks first when deleting would lose work, and on to the
//! next conflicted file either way.

use components::{Button, ButtonStyle, ConfirmButton, ConfirmState, IconName};
use gpui::{AnyElement, Context, div, prelude::*};
use model::ConflictSide;
use theme::ActiveTheme;

use super::MainView;
use crate::{editor::ConflictStep, view_callback};

/// What a mock does with a file one side deleted, once it's open.
#[cfg(feature = "mocks")]
#[derive(Clone, Copy)]
pub enum Settle {
    Keep,
    PressDelete,
}

impl MainView {
    /// Keeps the selected file, or presses Delete once, as soon as its sides are read.
    #[cfg(feature = "mocks")]
    pub fn settle_deleted_when_open(&mut self, settle: Settle, cx: &mut Context<Self>) {
        let mut settled = false;
        cx.observe(&self.half.editor, move |this, editor, cx| {
            if !settled && editor.read(cx).deleted_side(cx).is_some() {
                settled = true;
                match settle {
                    Settle::Keep => this.resolve(true, cx),
                    Settle::PressDelete => this.press_delete(cx),
                }
            }
        })
        .detach();
    }

    /// Where `side` deleted the selected file, with Keep and Delete.
    pub(in crate::project) fn render_deleted_side(
        &self,
        side: ConflictSide,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let deleted_on = self.half.editor.read(cx).deleted_on(side);
        let keep = Button::new("keep-file", "Keep")
            .icon(IconName::Check)
            .style(ButtonStyle::Outline)
            .small()
            .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.resolve(true, cx)
            }));
        let tooltip = match self.half.delete_file {
            ConfirmState::Armed => "Discards your edits",
            _ => "Delete file",
        };
        let delete = ConfirmButton::new("delete-file", IconName::Trash2, "Delete?")
            .bordered()
            .tooltip(tooltip)
            .state(self.half.delete_file.clone())
            .on_arm(view_callback(cx, |this: &mut Self, _, cx| {
                this.press_delete(cx)
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| {
                this.delete_selected(cx)
            }))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm_delete(cx);
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| format!("deleted-on:{deleted_on}"))
                    .text_color(cx.theme().colors.diff_modified)
                    .child(deleted_on),
            )
            .child(keep)
            .child(delete)
            .into_any_element()
    }

    /// Delete's first press: it asks when deleting would lose work Git has no copy of, and
    /// otherwise deletes. Trust comes before the question, which asks about the file as it is by
    /// then.
    pub fn press_delete(&mut self, cx: &mut Context<Self>) {
        let trusted = self.worktree.trusted_or_ask(cx, |this, _, cx| {
            // Something else may have settled the file since.
            if this.half.editor.read(cx).deleted_side(cx).is_some() {
                this.press_delete(cx)
            }
        });
        if !trusted {
            return;
        }
        if self.half.editor.read(cx).deleting_loses_work(cx) {
            self.half.delete_file = ConfirmState::Armed;
            cx.notify();
        } else {
            self.delete_selected(cx);
        }
    }

    /// Takes back the question Delete asks. Says whether it was asking.
    pub(in crate::project) fn disarm_delete(&mut self, cx: &mut Context<Self>) -> bool {
        if self.half.delete_file != ConfirmState::Armed {
            return false;
        }
        self.half.delete_file = ConfirmState::Idle;
        cx.notify();
        true
    }

    /// Deletes the selected file, edits and all, which settles its conflict, then shows the next
    /// conflicted file.
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.selected().cloned() else {
            return;
        };
        let next = self.conflicted_file(&key.path, ConflictStep::Next, cx);
        // Auto-save mustn't write the file back while Git deletes it.
        let document = self.half.editor.read(cx).document().cloned();
        if let Some(document) = &document {
            document.update(cx, |document, _| document.cancel_pending_save());
        }
        self.half.delete_file = ConfirmState::Running("Deleting…".into());
        let worktree = self.worktree.path.clone();
        let delete = self.worktree.projects.update(cx, |projects, cx| {
            projects.delete_file(&worktree, &key.path, cx)
        });
        cx.spawn(async move |this, cx| {
            // A failure is reported, and the file stays to try again.
            let deleted = delete.await.is_ok();
            this.update(cx, |this, cx| {
                this.half.delete_file = ConfirmState::Idle;
                if let Some(document) = document.filter(|_| deleted) {
                    document.update(cx, |document, cx| document.discard_edits(cx));
                }
                if deleted && this.selected() == Some(&key) {
                    if let Some(next) = &next {
                        this.select_uncommitted_path(next, cx);
                    }
                    this.close_gone_files(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
