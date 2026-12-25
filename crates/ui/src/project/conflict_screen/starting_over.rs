//! Start over puts a file's conflict back the way the merge left it, for one with no answer to take
//! back: put right or settled in another program, settled before Tarkka was restarted, or deleted.

use std::path::{Path, PathBuf};

use gpui::Context;

use super::{ConflictScreen, settling::Given, stops::Stop};

#[derive(PartialEq, Eq)]
pub(super) struct Before {
    path: PathBuf,
    /// None when it was gone from the disk.
    text: Option<String>,
    settled: bool,
}

impl ConflictScreen {
    /// Taking this back returns the text the file had.
    pub(super) fn start_over(&mut self, path: &Path, cx: &mut Context<Self>) {
        let again = path.to_path_buf();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.start_over(&again, cx));
        let Some(file) = self.round.file_mut(path).filter(|_| trusted) else {
            return;
        };
        let settled = file.is_settled(&self.worktree, cx);
        let Some(text) = file.text_mut() else {
            return;
        };
        let document = text.document.clone();
        let was = document.read(cx);
        let before = Before {
            path: path.to_path_buf(),
            text: was.is_editable().then(|| was.text().to_string()),
            settled,
        };
        // A save under way would write over what Git puts there.
        let saved = document.update(cx, |document, cx| document.saved(cx));
        text.starting_over = Some(cx.spawn(async move |this, cx| {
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
            self.round.arriving = true;
            self.arrive(cx);
        }
        // One that another program deleted had nothing to bring back.
        if before.text.is_some() || before.settled {
            self.round.given.push(Given::StartOver(before));
        }
        cx.notify();
    }

    pub(super) fn take_back_start_over(&mut self, before: Before, cx: &mut Context<Self>) {
        let Before {
            path,
            text,
            settled,
        } = before;
        let Some(file) = self.round.position(&path) else {
            return;
        };
        self.go_to(Stop { file, conflict: 0 }, cx);
        let Some(text) = text else {
            let worktree = self.worktree.path.clone();
            return self.worktree.projects.update(cx, |projects, cx| {
                projects.resolve_by_deleting(&worktree, &path, cx)
            });
        };
        let Some(document) = self.document_at(&path) else {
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
