//! Starts a merge, and finishes or aborts what Git stopped partway through.

use std::{
    mem,
    path::{Path, PathBuf},
};

use gpui::{Context, SharedString, Task, Window};
use model::{InProgress, LeftBy, Merged, Projects, Restore, Settling};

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
        let merge = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.merge(&worktree, branch, cx));
        cx.spawn(async move |this, cx| {
            if merge.await.ok() != Some(Merged::Conflicted) {
                return;
            }
            this.update(cx, |this, cx| this.stopped(cx)).ok();
        })
        .detach();
    }

    /// Has the message of the commit a cherry-pick stopped on ready, as [`Self::stopped`] has a
    /// merge's, and takes away what was there for the one before. A cherry-pick starts in another
    /// program, so this follows what Git is at.
    pub(super) fn follow_cherry_pick(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let copying = changes.copying().map(|it| &it.picked);
        if copying == self.copying.as_ref() {
            return;
        }
        let was = mem::replace(&mut self.copying, copying.cloned());
        if let Some(was) = was {
            let typed = self.message.read(cx).text().to_string();
            // With no commit made, what was typed for it isn't for the next one either.
            let left_over = self.copying.is_some() && typed != self.typed_before;
            if typed == was.message || self.committed_with == typed || left_over {
                self.message
                    .update(cx, |message, cx| message.set_text("", cx));
            }
        }
        self.committed_with = SharedString::default();
        if let Some(copying) = self.copying.clone() {
            self.offer_to_finish(copying.message, cx);
        }
    }

    /// Has `message` ready to finish with, and remembers what was typed for another commit.
    fn offer_to_finish(&mut self, message: SharedString, cx: &mut Context<Self>) {
        self.typed_before = self.message.read(cx).text().to_string().into();
        self.offer_message(message, cx);
    }

    /// A merge has Git's message ready here to commit it with, unless something else is typed.
    pub(super) fn stopped(&mut self, cx: &mut Context<Self>) {
        if let Some(merging) = self.worktree.changes(cx).merging().cloned() {
            self.offer_to_finish(merging.message, cx);
        }
        cx.emit(ChangesEvent::ResolvePicked(None));
    }

    /// Has `message` ready to commit with, unless something else is typed.
    pub(super) fn offer_message(&mut self, offered: SharedString, cx: &mut Context<Self>) {
        self.message.update(cx, |message, cx| {
            if message.text().to_string().is_empty() {
                message.set_text_from_top(offered, cx)
            }
        });
    }

    /// Commits the merge, or the commit a rebase or a cherry-pick stopped on, which goes on to the
    /// next. Conflicts left by anything else are just ended, with the stash popped onto them
    /// dropped, and committed from here when the user likes.
    pub(crate) fn finish(&mut self, box_shows: bool, window: &mut Window, cx: &mut Context<Self>) {
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.finish(box_shows, window, cx)
        };
        match self.trusted_in_progress(again, cx) {
            None => {}
            Some(InProgress::Settling(Settling {
                left_by: LeftBy::CherryPick(_),
                ..
            })) => self.take(Taking::CherryPick { box_shows }, window, cx),
            Some(InProgress::Settling(_)) => self.end_settling(Restore::Pop, cx),
            Some(InProgress::Merge(_)) => self.take(Taking::Merge { box_shows }, window, cx),
            Some(InProgress::Rebase(_)) => self.take(Taking::Rebase, window, cx),
        }
    }

    /// Commits what stopped and goes on to the next, as `go_on` does.
    pub(super) fn go_on(
        &mut self,
        go_on: impl FnOnce(&mut Projects, &Path, &mut Context<Projects>) -> Task<anyhow::Result<Merged>>
        + 'static,
        cx: &mut Context<Self>,
    ) {
        self.run_git(
            Control::Commit,
            go_on,
            |this, merged, cx| {
                cx.emit(ChangesEvent::UncommittedTaken);
                if merged == Merged::Conflicted {
                    this.stopped(cx);
                }
            },
            cx,
        );
    }

    /// The message typed here, or else the one `offered`, and whether what's typed is for another
    /// commit. It is when it was there before this one stopped and the box isn't in sight, as on
    /// the conflict screen.
    fn message_to_finish(
        &self,
        offered: &SharedString,
        box_shows: bool,
        cx: &Context<Self>,
    ) -> (String, bool) {
        let typed = self.message.read(cx).text().to_string();
        let for_another = !box_shows && typed == self.typed_before;
        match for_another || typed.trim().is_empty() {
            true => (offered.to_string(), for_another),
            false => (typed, for_another),
        }
    }

    pub(super) fn commit_cherry_pick(
        &mut self,
        box_shows: bool,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let changes = self.worktree.changes(cx);
        let Some(copying) = changes.copying() else {
            return;
        };
        let offered = &copying.picked.message;
        let (message, for_another) = self.message_to_finish(offered, box_shows, cx);
        if !for_another && !changes.copies_nothing() {
            self.committed_with = message.clone().into();
        }
        self.go_on(
            |projects, worktree, cx| projects.continue_cherry_pick(worktree, message, unsaved, cx),
            cx,
        );
    }

    pub(super) fn commit_merge(
        &mut self,
        box_shows: bool,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(merging) = self.worktree.changes(cx).merging().cloned() else {
            return;
        };
        let (message, for_another) = self.message_to_finish(&merging.message, box_shows, cx);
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
