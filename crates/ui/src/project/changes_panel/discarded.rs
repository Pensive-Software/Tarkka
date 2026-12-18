//! The line a discard leaves on the timeline where its files were, which offers Undo for a while.

use components::IconName;
use gpui::{AnyElement, Context, SharedString, div, prelude::*};
use model::{Discarded, FileChange, FileKey, Source};

use super::{ChangesEvent, ChangesPanel, undo_line::UndoLine};

/// What discarding a file's changes does to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiscardVerb {
    /// Puts it back as the last commit has it.
    Discard,
    /// Deletes it, since no commit has it.
    Delete,
}

impl DiscardVerb {
    pub fn of(file: &FileChange) -> Self {
        Self::deleting(file.is_new())
    }

    fn deleting(deleted: bool) -> Self {
        if deleted { Self::Delete } else { Self::Discard }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Discard => IconName::RotateCcw,
            Self::Delete => IconName::Trash2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Discard => "Discard changes",
            Self::Delete => "Delete file",
        }
    }

    /// What the palette calls it for the file named `name`.
    pub fn command(self, name: &str) -> String {
        match self {
            Self::Discard => format!("Discard changes to {name}"),
            Self::Delete => format!("Delete {name}"),
        }
    }

    fn done(self) -> &'static str {
        match self {
            Self::Discard => "Discarded",
            Self::Delete => "Deleted",
        }
    }
}

impl ChangesPanel {
    /// Brings back the discard whose stash is at `sha`, and picks its first file again.
    fn undo_discard(&mut self, sha: SharedString, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        let first = {
            let mut discarded = self.worktree.state.read(cx).discarded();
            let discarded = discarded.find(|discarded| discarded.sha == sha);
            discarded.and_then(|discarded| discarded.paths.first().cloned())
        };
        let undo = self.worktree.projects.update(cx, |projects, cx| {
            projects.undo_discard(&worktree, &sha, cx)
        });
        cx.spawn(async move |this, cx| {
            if undo.await.is_err() {
                return;
            }
            this.update(cx, |this, cx| {
                let key = first.map(|path| FileKey {
                    source: Source::Uncommitted,
                    path,
                });
                if let Some(key) = key.filter(|key| this.worktree.changes(cx).find(key).is_some()) {
                    cx.emit(ChangesEvent::Picked { key, symbol: None });
                }
            })
            .ok();
        })
        .detach();
    }

    /// The line a discard leaves where its files were: what was discarded, and Undo. The discard
    /// doesn't end while the pointer is on it.
    pub(super) fn discarded_line(&self, sha: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let found = {
            let mut discarded = self.worktree.state.read(cx).discarded();
            let discarded = discarded.find(|discarded| discarded.sha == *sha);
            discarded.map(|it| (DiscardVerb::deleting(it.deleted), files_named(it)))
        };
        let Some((verb, what)) = found else {
            return div().into_any_element();
        };
        let (held, undone) = (sha.clone(), sha.clone());
        let line = UndoLine {
            kind: "discard",
            id: sha.clone(),
            icon: verb.icon(),
            done: verb.done(),
            what,
            hold: move |this: &mut Self, hovered, cx: &mut Context<Self>| {
                let worktree = this.worktree.path.clone();
                this.worktree.projects.update(cx, |projects, cx| {
                    projects.hold_discarded(&worktree, &held, hovered, cx)
                });
            },
            undo: move |this: &mut Self, cx: &mut Context<Self>| {
                this.undo_discard(undone.clone(), cx)
            },
        };
        self.undo_line(line, cx)
    }
}

/// The one file's name, or how many files there were.
fn files_named(discarded: &Discarded) -> SharedString {
    match &discarded.paths[..] {
        [path] => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().into_owned().into()
        }
        paths => format!("{} files", paths.len()).into(),
    }
}
