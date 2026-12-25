//! Opens the conflict screen over the project while a merge is left to finish, and takes it away:
//! when the user goes back, when something else is asked to show, and when the merge ends.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Focusable, Subscription, Window, prelude::*};

use super::{
    ProjectView, TrustWanted,
    conflict_screen::{ConflictScreen, Left},
};

/// The screen of the merge left to finish, once it's been opened.
pub(super) struct Resolving {
    screen: Entity<ConflictScreen>,
    /// Whether it shows in place of the project.
    open: bool,
    _subscriptions: [Subscription; 2],
}

impl ProjectView {
    /// The conflict screen, while it shows in place of the project.
    pub(crate) fn conflict_screen(&self) -> Option<&Entity<ConflictScreen>> {
        let resolving = self.resolving.as_ref()?;
        resolving.open.then_some(&resolving.screen)
    }

    /// Whether the merge left to finish stopped on the file at `path`.
    pub(super) fn merge_stopped_on(&self, path: &Path, cx: &Context<Self>) -> bool {
        let changes = self.worktree.changes(cx);
        let merging = changes.merging();
        merging.is_some_and(|merging| merging.conflicted.iter().any(|it| it == path))
    }

    /// Shows the conflicts of the merge left to finish in place of the project, at the file at
    /// `path` or the first one left. What was answered there before is as it was.
    pub(super) fn resolve_conflicts(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.worktree.changes(cx).merging().is_none() {
            return;
        }
        let worktree = self.worktree.clone();
        let resolving = self.resolving.get_or_insert_with(|| {
            let screen = cx.new(|cx| ConflictScreen::new(worktree, window, cx));
            let left = cx.subscribe_in(&screen, window, |this, _, _: &Left, window, cx| {
                this.leave_conflicts(cx);
                window.focus(&this.focus_handle, cx);
            });
            let trust = cx.subscribe(&screen, |_, _, wanted: &TrustWanted, cx| {
                cx.emit(wanted.clone())
            });
            Resolving {
                screen,
                open: false,
                _subscriptions: [left, trust],
            }
        });
        resolving.open = true;
        let screen = resolving.screen.clone();
        screen.update(cx, |screen, cx| screen.open(path.as_deref(), cx));
        (self.changes_panel).update(cx, |panel, cx| panel.forget_hover(cx));
        window.focus(&screen.focus_handle(cx), cx);
        cx.notify();
    }

    /// Shows the project again, and keeps the screen as it is to come back to.
    pub(super) fn leave_conflicts(&mut self, cx: &mut Context<Self>) {
        if let Some(resolving) = self.resolving.as_mut().filter(|it| it.open) {
            resolving.open = false;
            cx.notify();
        }
    }

    /// Lets the screen go once its merge has ended.
    pub(super) fn follow_merge(&mut self, cx: &mut Context<Self>) {
        if self.resolving.is_some() && self.worktree.changes(cx).merging().is_none() {
            self.resolving = None;
            cx.notify();
        }
    }
}
