//! Reverting a commit from its menu: how it goes, on the commit's row, and the line under the
//! uncommitted files that offers to undo it.

use components::IconName;
use gpui::{AnyElement, App, Context, SharedString, div, prelude::*};
use model::{Reverted, short_sha};
use theme::ActiveTheme;

use super::{ChangesEvent, ChangesPanel, undo_line::UndoLine};
use crate::project::Control;

impl ChangesPanel {
    pub(super) fn revert(&mut self, sha: SharedString, cx: &mut Context<Self>) {
        self.reverting = Some(sha.clone());
        self.run_git(
            Control::Revert,
            move |projects, worktree, cx| projects.revert(worktree, sha, cx),
            |this, reverted, cx| this.show_reverted(reverted, cx),
            cx,
        );
    }

    fn show_reverted(&mut self, reverted: Reverted, cx: &mut Context<Self>) {
        self.close_commit(cx);
        self.set_uncommitted_open(true, cx);
        self.offer_message(reverted.message, cx);
        cx.emit(ChangesEvent::Reverted);
        if reverted.conflicted {
            cx.emit(ChangesEvent::ResolvePicked(None));
        }
    }

    fn undo_revert(&mut self, cx: &mut Context<Self>) {
        let message = self.revert_message(cx);
        let worktree = self.worktree.path.clone();
        let undo =
            (self.worktree.projects).update(cx, |projects, cx| projects.undo_revert(&worktree, cx));
        cx.spawn(async move |this, cx| {
            if undo.await.is_ok() {
                this.update(cx, |this, cx| this.withdraw_message(message, cx))
                    .ok();
            }
        })
        .detach();
    }

    pub(super) fn revert_message(&self, cx: &App) -> Option<SharedString> {
        let reverted = self.worktree.state.read(cx).reverted();
        reverted.map(|reverted| reverted.message.clone())
    }

    /// Whether the row of the commit at `sha` says how reverting it goes, in place of the SHA.
    pub(super) fn shows_reverting(&self, sha: &SharedString, cx: &App) -> bool {
        let running = self.worktree.is_running(Control::Revert, cx);
        self.reverting.as_ref() == Some(sha) && self.is_shown(Control::Revert, running, cx)
    }

    /// `None` on every row but the one whose menu opened last. It's there, empty, from then on, so a
    /// failure never toasts before the row shows it.
    pub(super) fn revert_result(
        &self,
        sha: &SharedString,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.reverting.as_ref() != Some(sha) {
            return None;
        }
        let button = self.shows_reverting(sha, cx).then(|| {
            div()
                .flex()
                .items_center()
                .h(cx.density().row_height)
                .child(
                    self.result_button("revert", Control::Revert, "Reverting…", cx)
                        .small()
                        .busy(self.worktree.is_running(Control::Revert, cx)),
                )
        });
        let result = self.with_notice(Control::Revert, div().children(button), cx);
        Some(result.into_any_element())
    }

    pub(super) fn reverted_line(&self, sha: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let line = UndoLine {
            kind: "revert",
            id: sha.clone(),
            icon: IconName::Undo2,
            done: "Reverted",
            what: short_sha(sha).to_owned().into(),
            // It stays until the revert is committed.
            hold: |_: &mut Self, _, _: &mut Context<Self>| {},
            undo: Self::undo_revert,
        };
        self.undo_line(line, cx)
    }
}
