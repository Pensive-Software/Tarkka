//! Has Git follow the answers: a file is saved and staged once its last conflict has both of its
//! own, and is conflicted again when one is taken back. Taking back goes through every answer
//! given, the latest first, whichever file it's in. A file one side deleted is deleted in place of
//! being staged when that side was accepted, and comes back when it's taken back.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Window};
use model::{ConflictSide, Document, Version};

use super::{ConflictScreen, TakeBack, starting_over::Before, stops::Stop};
use crate::editor::{ConflictAnswered, ConflictsSettled, Editor};

impl ConflictScreen {
    /// Answering hands the keyboard back to the steps, wherever it was.
    pub(super) fn answered(
        &mut self,
        editor: &Entity<Editor>,
        answered: &ConflictAnswered,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(file) = self.files.iter().find(|file| file.editor == *editor) {
            let answer = Given::Answer(file.path.clone(), answered.conflict, answered.side);
            self.given.retain(|given| *given != answer);
            if answered.given {
                self.given.push(answer);
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Takes back the last answer given that still stands, and shows the conflict it's from. A file
    /// started over since goes back to what it was first.
    pub(super) fn take_back(&mut self, _: &TakeBack, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_ending(cx) {
            return;
        }
        while let Some(given) = self.given.pop() {
            let (path, conflict, side) = match given {
                Given::Answer(path, conflict, side) => (path, conflict, side),
                Given::StartOver(before) => return self.take_back_start_over(before, cx),
            };
            let Some(file) = self.files.iter().position(|file| file.path == path) else {
                continue;
            };
            if self.files[file].binary.is_some() {
                if self.files[file].is_settled(&self.worktree, cx) {
                    self.go_to(Stop { file, conflict }, cx);
                    return self.answer_binary(&path, side, None, cx);
                }
                continue;
            }
            let editor = self.files[file].editor.clone();
            if editor.read(cx).has_answer(conflict, side) {
                self.go_to(Stop { file, conflict }, cx);
                return editor.update(cx, |editor, cx| editor.answer(conflict, side, None, cx));
            }
        }
    }

    pub(super) fn conflicts_settled(
        &mut self,
        editor: Entity<Editor>,
        _: &ConflictsSettled,
        cx: &mut Context<Self>,
    ) {
        if let Some(file) = self.files.iter().find(|file| file.editor == editor) {
            self.follow_answers(&file.path.clone(), cx);
        }
    }

    /// Settles the file at `path` in Git once every conflict it had has its answers and no marker is
    /// left behind, or leaves it conflicted there again when one no longer does. One settled already
    /// is saved and staged again when an answer changed its text. Does nothing while the two agree,
    /// or once Git is ending it, when what's on disk may be the next commit's.
    pub(super) fn follow_answers(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.is_ending(cx) {
            return;
        }
        let Some(file) = self.files.iter_mut().find(|file| file.path == path) else {
            return;
        };
        let editor = file.editor.read(cx);
        let answered = editor.answered_conflicts();
        let done = !answered.is_empty()
            && answered.iter().all(|answered| *answered)
            && editor.stray_marker_count() == 0;
        if answered.is_empty() {
            return;
        }
        if !done {
            file.settling = None;
        }
        let settled = file.is_settled(&self.worktree, cx);
        let unsaved = file.editor.read(cx).document();
        let unsaved = unsaved.is_some_and(|document| document.read(cx).is_dirty());
        if done == settled && !(done && unsaved) {
            return;
        }
        let again = path.to_path_buf();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.follow_answers(&again, cx));
        if !trusted {
            return;
        }
        if done {
            return self.settle(path, cx);
        }
        let had = file.deleted.take().map(Version::Text);
        let worktree = self.worktree.path.clone();
        self.worktree.projects.update(cx, |projects, cx| {
            projects.reopen_conflict(&worktree, path, had, cx)
        });
        if let Some(document) = self.document_at(path, cx) {
            document.update(cx, |document, cx| document.save(cx));
        }
    }

    /// Settles the file at `path` as it is, or as deleted when it's gone, for one with no conflict to
    /// answer.
    pub(super) fn mark_resolved(&mut self, path: &Path, cx: &mut Context<Self>) {
        let again = path.to_path_buf();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.mark_resolved(&again, cx));
        if trusted {
            self.settle(path, cx);
        }
    }

    /// Saves the file at `path`, then stages it as it is on disk, or deletes it, which is how Git
    /// records its conflicts as settled. When that fails, it's tried again the next time the file
    /// shows.
    pub(super) fn settle(&mut self, path: &Path, cx: &mut Context<Self>) {
        let document = self.document_at(path, cx);
        let Some(document) = document.filter(|document| document.read(cx).is_dirty()) else {
            return self.record(path, cx);
        };
        let of = path.to_path_buf();
        let saved = document.update(cx, |document, cx| document.saved(cx));
        let settling = cx.spawn(async move |this, cx| {
            if saved.await {
                this.update(cx, |this, cx| this.record(&of, cx)).ok();
            }
        });
        if let Some(file) = self.files.iter_mut().find(|file| file.path == path) {
            file.settling = Some(settling);
        }
    }

    fn record(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(file) = self.files.iter_mut().find(|file| file.path == path) else {
            return;
        };
        let editor = file.editor.read(cx);
        let deletes = editor.deletes_file();
        let document = editor.document().map(|document| document.read(cx));
        // One that's gone already comes back as Git has it.
        file.deleted = document
            .filter(|document| deletes && document.is_editable())
            .map(|document| document.text().to_string());
        // One kept after another program deleted it, which staging would take for deleting it.
        let gone = !deletes && editor.keeps_missing_file(cx);
        let worktree = self.worktree.path.clone();
        self.worktree.projects.update(cx, |projects, cx| {
            if deletes {
                return projects.resolve_by_deleting(&worktree, path, cx);
            }
            if gone {
                projects.reopen_conflict(&worktree, path, None, cx);
            }
            projects.mark_resolved(&worktree, path, cx)
        });
    }

    /// Stages the settled file at `path` again once more of it is saved, so the merge takes the
    /// file as it shows.
    pub(super) fn stage_again(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(file) = self.files.iter().find(|file| file.path == path) else {
            return;
        };
        let kept = !file.editor.read(cx).deletes_file();
        if kept && file.is_settled(&self.worktree, cx) && self.worktree.trusted(cx) {
            let worktree = self.worktree.path.clone();
            self.worktree.projects.update(cx, |projects, cx| {
                projects.mark_resolved(&worktree, path, cx)
            });
        }
    }

    pub(super) fn document_at(&self, path: &Path, cx: &Context<Self>) -> Option<Entity<Document>> {
        let file = self.files.iter().find(|file| file.path == path)?;
        file.editor.read(cx).document().cloned()
    }
}

/// Something done to a file that can be taken back.
#[derive(PartialEq, Eq)]
pub(super) enum Given {
    /// An answer that stands: the file it's in, which of the conflicts there it's for, and its
    /// side.
    Answer(PathBuf, usize, ConflictSide),
    StartOver(Before),
}
