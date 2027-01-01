//! Starts a merge, and finishes or aborts what Git stopped partway through.

use std::path::PathBuf;

use gpui::{Context, SharedString, Window};
use model::{InProgress, Projects, Restore};

use super::{ChangesEvent, ChangesPanel, unsaved::Taking};
use crate::project::Control;

impl ChangesPanel {
    pub(crate) fn merge(&mut self, branch: SharedString, cx: &mut Context<Self>) {
        let again = branch.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, |this, _, cx| this.merge(again, cx));
        if !trusted {
            return;
        }
        let worktree = self.worktree.path.clone();
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.merge(&worktree, branch, cx))
            .detach();
    }

    /// A merge has Git's message ready here to commit it with, unless something else is typed.
    pub(super) fn stopped(&mut self, cx: &mut Context<Self>) {
        if let Some(merging) = self.worktree.changes(cx).merging().cloned() {
            self.typed_before_merge = self.message.read(cx).text().to_string().into();
            self.merge_message = Some(merging.message.clone());
            self.offer_message(merging.message, cx);
        }
        cx.emit(ChangesEvent::ResolvePicked(None));
    }

    /// Takes Git's message back once the merge is over, whichever window ended it.
    pub(super) fn follow_merge(&mut self, cx: &mut Context<Self>) {
        if self.worktree.changes(cx).merging().is_none()
            && let Some(offered) = self.merge_message.take()
            && offered == *self.message.read(cx).text()
        {
            self.message
                .update(cx, |message, cx| message.set_text("", cx));
        }
    }

    /// Has `message` ready to commit with, unless something else is typed.
    pub(super) fn offer_message(&mut self, offered: SharedString, cx: &mut Context<Self>) {
        self.message.update(cx, |message, cx| {
            if message.text().to_string().is_empty() {
                message.set_text_from_top(offered, cx)
            }
        });
    }

    /// Commits the merge, or the commit a rebase stopped on, which goes on to the next. Conflicts
    /// left by anything else are just ended, with the stash popped onto them dropped, and committed
    /// from here when the user likes.
    pub(crate) fn finish(&mut self, box_shows: bool, window: &mut Window, cx: &mut Context<Self>) {
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.finish(box_shows, window, cx)
        };
        match self.trusted_in_progress(again, cx) {
            None => {}
            Some(InProgress::Settling(_)) => self.end_settling(Restore::Pop, cx),
            Some(InProgress::Merge(_)) => self.take(Taking::Merge { box_shows }, window, cx),
            Some(InProgress::Rebase(_)) => self.take(Taking::Rebase, window, cx),
        }
    }

    pub(super) fn continue_rebase(&mut self, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.continue_rebase(worktree, unsaved, cx),
            |_, _, cx| cx.emit(ChangesEvent::UncommittedTaken),
            cx,
        );
    }

    /// Takes the message typed here, or else Git's. Without the `box_shows`, as on the conflict
    /// screen, what was typed before the merge is for another commit.
    pub(super) fn commit_merge(
        &mut self,
        box_shows: bool,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(merging) = self.worktree.changes(cx).merging().cloned() else {
            return;
        };
        let typed = self.message.read(cx).text().to_string();
        let for_another = !box_shows && typed == self.typed_before_merge;
        let message = match for_another || typed.trim().is_empty() {
            true => merging.message.to_string(),
            false => typed,
        };
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.commit(worktree, message, unsaved, cx),
            move |this, (), cx| match for_another {
                true => cx.emit(ChangesEvent::UncommittedTaken),
                false => this.committed(cx),
            },
            cx,
        );
    }

    /// Ends a stash's settled conflicts, and leaves it in the list.
    pub(crate) fn keep_stash(&mut self, cx: &mut Context<Self>) {
        if let Some(InProgress::Settling(_)) =
            self.trusted_in_progress(|this, _, cx| this.keep_stash(cx), cx)
        {
            self.end_settling(Restore::Apply, cx)
        }
    }

    fn end_settling(&mut self, restore: Restore, cx: &mut Context<Self>) {
        let picked = self.worktree.changes(cx).picked().cloned();
        self.run_git(
            Control::Commit,
            move |projects, worktree, cx| projects.end_settling(worktree, restore, cx),
            move |this, (), cx| {
                if let Some(picked) = picked {
                    this.offer_message(picked.message, cx);
                }
            },
            cx,
        );
    }

    pub(crate) fn abort(&mut self, cx: &mut Context<Self>) {
        self.aborting = None;
        let Some(in_progress) = self.trusted_in_progress(|this, _, cx| this.abort(cx), cx) else {
            return;
        };
        let abort = match in_progress {
            InProgress::Merge(_) => Projects::abort_merge,
            InProgress::Rebase(_) => Projects::abort_rebase,
            InProgress::Settling(_) if self.worktree.state.read(cx).abortable().is_some() => {
                Projects::undo_revert
            }
            InProgress::Settling(_) => return,
        };
        let merging = self.worktree.changes(cx).merging().cloned();
        let offered = merging.map(|it| it.message);
        let offered = offered.or_else(|| self.revert_message(cx));
        let done =
            move |this: &mut Self, (), cx: &mut Context<Self>| this.withdraw_message(offered, cx);
        self.run_git(Control::Abort, abort, done, cx);
    }

    /// Empties the commit box of the message that something `offered` before it was taken back.
    pub(super) fn withdraw_message(
        &mut self,
        offered: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        match offered.is_some_and(|offered| offered == *self.message.read(cx).text()) {
            true => self.committed(cx),
            false => cx.emit(ChangesEvent::UncommittedTaken),
        }
    }

    /// What's left to finish, or `None` when there's nothing or the window has to ask for trust
    /// first. It then does `again`, unless something else took its place, which wasn't asked about.
    fn trusted_in_progress(
        &self,
        again: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Option<InProgress> {
        let in_progress = self.worktree.changes(cx).in_progress.clone()?;
        let asked = in_progress.clone();
        let trusted = self.worktree.trusted_or_ask(cx, move |this, window, cx| {
            if this.worktree.changes(cx).in_progress.as_ref() == Some(&asked) {
                again(this, window, cx)
            }
        });
        trusted.then_some(in_progress)
    }
}
