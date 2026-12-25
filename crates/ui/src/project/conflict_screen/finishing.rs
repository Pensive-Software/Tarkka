//! Ends the merge or the rebase from the conflict screen: commits once every file is settled, which
//! takes a rebase on to its next commit, or aborts once that's asked twice. The project does the Git
//! work, since it outlives the screen.

use gpui::{Context, Entity, Task, Window};
use model::{Document, GitWork};

use super::{ConflictScreen, ScreenEvent, binary_file::BinaryFile, file::ConflictFile};
use crate::project::CommitStaged;

/// How it's being ended.
#[derive(Default)]
pub(super) enum Ending {
    #[default]
    Not,
    /// Abort was pressed once, and asks before it aborts.
    AbortArmed,
    /// Saving what was typed since the files settled, before the commit takes them.
    Saving { _task: Task<()> },
}

impl ConflictScreen {
    /// Whether Git is committing, or about to.
    pub(super) fn is_committing(&self, cx: &Context<Self>) -> bool {
        let works = [GitWork::Commit, GitWork::ContinueRebase];
        matches!(self.ending, Ending::Saving { .. })
            || works
                .into_iter()
                .any(|work| self.worktree.is_running(work, cx))
    }

    pub(super) fn is_aborting(&self, cx: &Context<Self>) -> bool {
        let works = [GitWork::AbortMerge, GitWork::AbortRebase];
        works
            .into_iter()
            .any(|work| self.worktree.is_running(work, cx))
    }

    /// Whether Git is ending it as the files are, so nothing here may change them.
    pub(super) fn is_ending(&self, cx: &Context<Self>) -> bool {
        self.is_committing(cx) || self.is_aborting(cx)
    }

    /// Takes the keyboard from the result once Git is ending it, so nothing more is typed there.
    pub(super) fn stop_typing(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_ending(cx) && self.is_typing(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub(super) fn can_commit(&self, cx: &Context<Self>) -> bool {
        let changes = self.worktree.changes(cx);
        (changes.can_commit() || changes.can_continue_rebase())
            && !self.is_ending(cx)
            && !self.files.iter().any(ConflictFile::is_starting_over)
    }

    pub(super) fn commit_staged(
        &mut self,
        _: &CommitStaged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit(window, cx);
    }

    /// Commits the files as they show, saving any typed in since they settled. One that can't
    /// be saved says so, and nothing is committed.
    pub(super) fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        let editors = self.files.iter().map(|file| file.editor.read(cx));
        let unsaved: Vec<_> = editors
            .filter(|editor| !editor.deletes_file())
            .filter_map(|editor| editor.document().cloned())
            .filter(|document| document.read(cx).is_dirty())
            .collect();
        let saves: Vec<_> = unsaved
            .iter()
            .map(|document| document.update(cx, Document::saved))
            .collect();
        let task = cx.spawn(async move |this, cx| {
            let mut saved = true;
            for save in saves {
                saved &= save.await;
            }
            this.update(cx, |this, cx| {
                this.ending = Ending::Not;
                if saved {
                    cx.emit(ScreenEvent::CommitWanted);
                }
                cx.notify();
            })
            .ok();
        });
        self.ending = Ending::Saving { _task: task };
        self.stop_typing(window, cx);
        cx.notify();
    }

    pub(super) fn arm_abort(&mut self, cx: &mut Context<Self>) {
        if !self.is_committing(cx) {
            self.ending = Ending::AbortArmed;
            cx.notify();
        }
    }

    /// Takes back the question Abort asks, and says whether it was asking.
    pub(super) fn disarm_abort(&mut self, cx: &mut Context<Self>) -> bool {
        let armed = matches!(self.ending, Ending::AbortArmed);
        if armed {
            self.ending = Ending::Not;
            cx.notify();
        }
        armed
    }

    /// Aborts it. Edits waiting to be saved wait on, so none lands on the files Git puts
    /// back.
    pub(super) fn abort(&mut self, cx: &mut Context<Self>) {
        self.disarm_abort(cx);
        for document in self.documents(cx) {
            document.update(cx, |document, _| document.cancel_pending_save());
        }
        cx.emit(ScreenEvent::AbortWanted);
    }

    /// Whether aborting loses an answer given here, now or before a restart, or text typed into
    /// a conflict's result, or a file of someone's own in place of a binary one. Aborting a rebase
    /// loses the ones from the commits before too.
    pub(super) fn has_answers(&self, cx: &Context<Self>) -> bool {
        let worked_on = |file: &ConflictFile| {
            file.is_settled(&self.worktree, cx)
                || file.editor.read(cx).has_own_text()
                || file.binary.as_ref().is_some_and(BinaryFile::is_own)
        };
        self.went_on || !self.given.is_empty() || self.files.iter().any(worked_on)
    }

    /// Lets go of the answers that weren't saved once an abort put the files back, so they never
    /// overwrite those.
    pub fn ended(&mut self, cx: &mut Context<Self>) {
        // The abort counts as running until the changes it left are read, which is now.
        if !self.is_aborting(cx) {
            return;
        }
        for document in self.documents(cx) {
            document.update(cx, |document, cx| {
                if document.is_dirty() {
                    document.discard_edits(cx);
                    document.reload(cx);
                }
            });
        }
    }

    fn documents(&self, cx: &Context<Self>) -> Vec<Entity<Document>> {
        let files = self.files.iter();
        files
            .filter_map(|file| file.editor.read(cx).document().cloned())
            .collect()
    }
}
