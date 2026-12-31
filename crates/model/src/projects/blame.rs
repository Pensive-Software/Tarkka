//! Asks Git which commit each line of an open file is from.

use std::path::Path;

use gpui::{Context, Entity};

use super::Projects;
use crate::{Document, DocumentSide, Failure};

impl Projects {
    /// Has [`Document::blame`] say which commit each line of `document` is from, now and whenever
    /// its commit or committed text changes. Tries again what couldn't be read. A failure is held
    /// for the badge without a toast.
    pub fn read_blame(
        &mut self,
        worktree: &Path,
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        document.update(cx, |document, _| document.want_blame());
        self.follow_blame(worktree, document, cx);
    }

    /// Reads what [`Self::read_blame`] was asked for and hasn't been read yet.
    pub(super) fn follow_blame(
        &mut self,
        worktree: &Path,
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        for side in [DocumentSide::Base, DocumentSide::New] {
            let asked = document.update(cx, |document, _| document.ask_blame(side));
            let Some(file) = asked else {
                continue;
            };
            let read = self.call_git(
                worktree,
                Failure::quiet(format!("Couldn't read blame for {}", file.path.display())),
                {
                    let file = file.clone();
                    move |git, worktree, trust| git.blame(worktree, trust, &file)
                },
                cx,
            );
            let document = document.downgrade();
            cx.spawn(async move |_, cx| {
                let answer = read.await;
                document
                    .update(cx, |it, cx| it.answer_blame(side, &file, answer, cx))
                    .ok();
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests;
