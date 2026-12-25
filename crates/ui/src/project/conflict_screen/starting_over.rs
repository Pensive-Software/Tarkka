//! Start over puts a file's conflict back the way the merge left it, for one with no answer to take
//! back: put right or settled in another program, settled before Tarkka was restarted, or deleted.

use std::path::{Path, PathBuf};

use gpui::Context;

use super::{ConflictScreen, settling::Given, stops::Stop};

/// A file as it was before it was started over.
#[derive(PartialEq, Eq)]
pub(super) struct Before {
    path: PathBuf,
    /// None when it was gone from the disk.
    text: Option<String>,
    settled: bool,
}

impl ConflictScreen {
    /// Puts the file at `path` back as the merge left it, and goes to its first conflict. Taking
    /// that back returns the text it had.
    pub(super) fn start_over(&mut self, path: &Path, cx: &mut Context<Self>) {
        let again = path.to_path_buf();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.start_over(&again, cx));
        let Some(document) = self.document_at(path, cx).filter(|_| trusted) else {
            return;
        };
        let Some(file) = self.files.iter_mut().find(|file| file.path == path) else {
            return;
        };
        let was = document.read(cx);
        let before = Before {
            path: path.to_path_buf(),
            text: was.is_editable().then(|| was.text().to_string()),
            settled: file.is_settled(&self.worktree, cx),
        };
        // A save under way would write over what Git puts there.
        let saved = document.update(cx, |document, cx| document.saved(cx));
        file.starting_over = Some(cx.spawn(async move |this, cx| {
            saved.await;
            let restarted = this.update(cx, |this, cx| {
                document.update(cx, |document, cx| document.discard_edits(cx));
                let worktree = &this.worktree;
                worktree.projects.update(cx, |projects, cx| {
                    projects.restart_conflict(&worktree.path, &before.path, cx)
                })
            });
            let Ok(restarted) = restarted else {
                return;
            };
            // The backend reports a failure.
            if restarted.await.is_ok() {
                document
                    .update(cx, |document, cx| document.reloaded(cx))
                    .await;
                this.update(cx, |this, cx| this.started_over(before, cx))
                    .ok();
            }
        }));
    }

    fn started_over(&mut self, before: Before, cx: &mut Context<Self>) {
        if self.shown_path() == Some(&before.path) {
            self.arriving = true;
            self.arrive(cx);
        }
        // One that another program deleted had nothing to bring back.
        if before.text.is_some() || before.settled {
            self.given.push(Given::StartOver(before));
        }
        cx.notify();
    }

    /// Puts back what a file had `before` it was started over, settled again if it was.
    pub(super) fn take_back_start_over(&mut self, before: Before, cx: &mut Context<Self>) {
        let Before {
            path,
            text,
            settled,
        } = before;
        let Some(file) = self.files.iter().position(|file| file.path == path) else {
            return;
        };
        self.go_to(Stop { file, conflict: 0 }, cx);
        let Some(text) = text else {
            let worktree = self.worktree.path.clone();
            return self.worktree.projects.update(cx, |projects, cx| {
                projects.resolve_by_deleting(&worktree, &path, cx)
            });
        };
        let Some(document) = self.document_at(&path, cx) else {
            return;
        };
        document.update(cx, |document, cx| {
            document.break_undo_group();
            document.edit(0..document.text().len_bytes(), &text, cx);
            document.break_undo_group();
        });
        match settled {
            true => self.settle(&path, cx),
            false => document.update(cx, |document, cx| document.save(cx)),
        }
    }
}
