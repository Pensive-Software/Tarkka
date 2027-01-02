//! Opens the conflict screen over the project while something with conflicts is in progress, and
//! takes it away: when the user goes back, when something else is asked to show, and when that ends.

use std::path::PathBuf;

use gpui::{Context, Entity, Focusable, Subscription, Window, prelude::*};

use super::{
    Control, Panel, ProjectView, TrustWanted,
    conflict_screen::{ConflictScreen, ScreenEvent},
};

/// Kept once it's opened, so what was answered is there to come back to.
pub(super) struct Resolving {
    screen: Entity<ConflictScreen>,
    /// Whether it shows in place of the project.
    open: bool,
    _subscriptions: [Subscription; 2],
}

impl Resolving {
    /// Whether or not it shows.
    pub fn screen(&self) -> &Entity<ConflictScreen> {
        &self.screen
    }
}

impl ProjectView {
    /// `None` while the project shows.
    pub(crate) fn conflict_screen(&self) -> Option<&Entity<ConflictScreen>> {
        let resolving = self.resolving.as_ref()?;
        resolving.open.then_some(&resolving.screen)
    }

    /// Opens at the file at `path`, or at the first one left.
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
        // It can open by itself, while the palette or Settings has the keyboard over the project.
        if self.focus_handle.contains_focused(window, cx) {
            window.focus(&screen.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Keeps the screen as it is to come back to.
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
                (self.changes_panel).update(cx, |panel, cx| panel.finish(false, window, cx))
            }
            ScreenEvent::KeepStashWanted => {
                (self.changes_panel).update(cx, |panel, cx| panel.keep_stash(cx))
            }
            ScreenEvent::AbortWanted => self.abort(cx),
        }
    }

    /// Takes the screen to where Git is now, and lets it go once the merge or the rebase has ended.
    /// Changes shows in its place then, and when a rebase waits with nothing to settle. While Git is
    /// still making commits, the screen stays as it is, since the next one may stop.
    pub(super) fn follow_conflicts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let Some(in_progress) = &changes.in_progress else {
            if let Some(Resolving { screen, open, .. }) = self.resolving.take() {
                screen.update(cx, |screen, cx| screen.ended(cx));
                if open {
                    self.show_panel(Panel::Changes, cx);
                }
                cx.notify();
            }
            return;
        };
        if self.worktree.is_running(Control::Commit, cx) {
            return;
        }
        if let Some(Resolving { screen, open, .. }) = &self.resolving {
            screen.update(cx, |screen, cx| screen.follow(window, cx));
            if *open && in_progress.conflicted().is_empty() {
                self.show_panel(Panel::Changes, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests;
