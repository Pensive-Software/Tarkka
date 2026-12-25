//! Opens the conflict screen over the project while a merge or a rebase is left to finish, and
//! takes it away: when the user goes back, when something else is asked to show, and when that ends.

use std::path::PathBuf;

use gpui::{Context, Entity, Focusable, Subscription, Window, prelude::*};
use model::GitWork;

use super::{
    Panel, ProjectView, TrustWanted,
    conflict_screen::{ConflictScreen, ScreenEvent},
};

/// The screen of what's left to finish, once it's been opened.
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

    /// Shows the conflicts of what's left to finish in place of the project, at the file at
    /// `path` or the first one left. What was answered there before is as it was.
    pub(super) fn resolve_conflicts(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changes = self.worktree.changes(cx);
        let in_progress = changes.in_progress.as_ref();
        if in_progress.is_none_or(|it| it.conflicted().is_empty()) {
            return;
        }
        let worktree = self.worktree.clone();
        let resolving = self.resolving.get_or_insert_with(|| {
            let screen = cx.new(|cx| ConflictScreen::new(worktree, window, cx));
            let happened = cx.subscribe_in(&screen, window, Self::follow_screen);
            let trust = cx.subscribe(&screen, |_, _, wanted: &TrustWanted, cx| {
                cx.emit(wanted.clone())
            });
            Resolving {
                screen,
                open: false,
                _subscriptions: [happened, trust],
            }
        });
        resolving.open = true;
        let screen = resolving.screen.clone();
        screen.update(cx, |screen, cx| screen.open(path.as_deref(), cx));
        (self.changes_panel).update(cx, |panel, cx| panel.forget_hover(cx));
        // It can open by itself, while the palette or Settings has the keyboard over the project.
        if self.focus_handle.contains_focused(window, cx) {
            window.focus(&screen.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Shows the project again, and keeps the screen as it is to come back to.
    pub(super) fn leave_conflicts(&mut self, cx: &mut Context<Self>) {
        if let Some(resolving) = self.resolving.as_mut().filter(|it| it.open) {
            resolving.open = false;
            cx.notify();
        }
    }

    fn follow_screen(
        &mut self,
        _: &Entity<ConflictScreen>,
        event: &ScreenEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ScreenEvent::Left => {
                self.show_panel(Panel::Changes, cx);
                window.focus(&self.focus_handle, cx);
            }
            ScreenEvent::CommitWanted => {
                let rebasing = self.worktree.changes(cx).rebasing().is_some();
                self.changes_panel.update(cx, |panel, cx| match rebasing {
                    true => panel.continue_rebase(cx),
                    false => panel.commit_merge(cx),
                })
            }
            ScreenEvent::AbortWanted => self.abort(cx),
        }
    }

    /// Lets the screen go once its merge or rebase has ended, and shows Changes where it was. It
    /// shows Changes too when a rebase waits with nothing to settle, as when Git refused the next
    /// commit. While Git is still making commits, the next one may stop.
    pub(super) fn follow_conflicts(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if let Some(in_progress) = &changes.in_progress {
            let open = self.resolving.as_ref().is_some_and(|it| it.open);
            let waits = !self.worktree.is_running(GitWork::ContinueRebase, cx);
            if open && waits && in_progress.conflicted().is_empty() {
                self.show_panel(Panel::Changes, cx);
            }
            return;
        }
        let Some(resolving) = self.resolving.take() else {
            return;
        };
        (resolving.screen).update(cx, |screen, cx| screen.ended(cx));
        if resolving.open {
            self.show_panel(Panel::Changes, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
