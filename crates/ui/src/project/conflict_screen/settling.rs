//! Has Git follow the answers: a file is saved and staged once its last conflict is answered, or
//! deleted when the side that deleted it was accepted, and is conflicted again when an answer is
//! taken back.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Window};
use model::{ConflictSide, Document, Staging, Version};

use super::{ConflictScreen, TakeBack, file::Contents, starting_over::Before, stops::Stop};
use crate::editor::ConflictAnswered;

impl ConflictScreen {
    /// Answering hands the keyboard back to the steps, wherever it was.
    pub(super) fn answered(
        &mut self,
        path: &Path,
        answered: &ConflictAnswered,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = Given::Answer(path.to_path_buf(), answered.conflict, answered.side);
        self.round.given.retain(|given| *given != answer);
        if answered.given {
            self.round.given.push(answer);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Skips answers that no longer stand. A file started over since goes back to what it was
    /// first.
    pub(super) fn take_back(&mut self, _: &TakeBack, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_ending(cx) {
            return;
        }
        while let Some(given) = self.round.given.pop() {
            let (path, conflict, side) = match given {
                Given::Answer(path, conflict, side) => (path, conflict, side),
                Given::StartOver(before) => return self.take_back_start_over(before, cx),
            };
            let Some(file) = self.round.position(&path) else {
                continue;
            };
            let stop = Stop { file, conflict };
            match &self.round.files[file].contents {
                Contents::Text(text) if text.editor.read(cx).has_answer(conflict, side) => {
                    let editor = text.editor.clone();
                    self.go_to(stop, cx);
                    return editor.update(cx, |editor, cx| editor.answer(conflict, side, None, cx));
                }
                Contents::Binary(binary) if binary.settled => {
                    self.go_to(stop, cx);
                    return self.answer_binary(&path, side, None, cx);
                }
                _ => {}
            }
        }
    }

    /// A file settled already is saved and staged again when an answer changed its text. Does
    /// nothing once Git is ending the merge or the rebase, when what's on disk may be the next
    /// commit's.
    pub(super) fn follow_answers(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.is_ending(cx) {
            return;
        }
        let Some(file) = self.round.file_mut(path) else {
            return;
        };
        let settled = file.is_settled(&self.worktree, cx);
        let Some(text) = file.text_mut() else {
            return;
        };
        if text.editor.read(cx).answered_conflicts().is_empty() {
            return;
        }
        let done = text.answered(cx).into_iter().all(|answered| answered);
        if !done {
            text.settling = None;
        }
        let unsaved = text.document.read(cx).is_dirty();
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
        let had = text.deleted.take().map(Version::Text);
        let document = text.document.clone();
        let worktree = self.worktree.path.clone();
        self.worktree.projects.update(cx, |projects, cx| {
            projects.reopen_conflict(&worktree, path, had, cx)
        });
        document.update(cx, |document, cx| document.save(cx));
    }

    /// Settles a file that has no conflict to answer. One that's gone is settled as deleted, and any
    /// markers in it have been asked about.
    pub(super) fn mark_resolved(&mut self, path: &Path, cx: &mut Context<Self>) {
        let again = path.to_path_buf();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.mark_resolved(&again, cx));
        if trusted {
            self.settle(path, cx);
        }
    }

    /// Returns whether Mark resolved was asking.
    pub(super) fn disarm_resolve(&mut self, cx: &mut Context<Self>) -> bool {
        let armed = self.round.leaving_markers.take().is_some();
        if armed {
            cx.notify();
        }
        armed
    }

    /// Staging or deleting the file is how Git records its conflicts as settled. When that fails,
    /// it's tried again the next time the file shows.
    pub(super) fn settle(&mut self, path: &Path, cx: &mut Context<Self>) {
        let document = self.document_at(path);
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
        if let Some(text) = self.round.text_mut(path) {
            text.settling = Some(settling);
        }
    }

    fn record(&mut self, path: &Path, cx: &mut Context<Self>) {
        let (mut deletes, mut gone) = (false, false);
        if let Some(text) = self.round.text_mut(path) {
            let (editor, document) = (text.editor.read(cx), text.document.read(cx));
            deletes = editor.deletes_file();
            // One that's gone already comes back as Git has it.
            let had = deletes && document.is_editable();
            text.deleted = had.then(|| document.text().to_string());
            // One kept after another program deleted it, which staging would take for deleting it.
            gone = !deletes && editor.keeps_missing_file(cx);
        }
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

    /// Without this, the merge or the rebase would take the file as it was when it settled, without
    /// what's been saved since.
    pub(super) fn stage_again(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(file) = self.round.file(path) else {
            return;
        };
        let kept = (file.text()).is_some_and(|text| !text.editor.read(cx).deletes_file());
        let changes = self.worktree.changes(cx);
        // One a stash brought back can be unstaged once it's settled, to leave out of a commit.
        let left_out = changes.unfinished().is_none()
            && (changes.file(path)).is_some_and(|file| file.staging() == Staging::Unstaged);
        if kept && !left_out && file.is_settled(&self.worktree, cx) && self.worktree.trusted(cx) {
            let worktree = self.worktree.path.clone();
            self.worktree.projects.update(cx, |projects, cx| {
                projects.mark_resolved(&worktree, path, cx)
            });
        }
    }

    pub(super) fn document_at(&self, path: &Path) -> Option<Entity<Document>> {
        Some(self.round.file(path)?.text()?.document.clone())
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
