//! A file a merge or a rebase stopped on, as the conflict screen has it: how reading it went, and
//! the text or the binary file it turned out to be.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, SharedString, Task, Window};
use model::{ConflictDocuments, ConflictedFile, Document, FileKey, Load, Opened, Source};

use super::{ConflictScreen, binary_file::BinaryFile, text_file::TextFile};
use crate::project::shown_worktree::ShownWorktree;

pub(super) struct ConflictFile {
    pub path: PathBuf,
    pub contents: Contents,
}

pub(super) enum Contents {
    /// It waits for its turn to be read.
    Unread,
    Reading,
    Failed(SharedString),
    Text(TextFile),
    Binary(Box<BinaryFile>),
}

pub(super) enum Left {
    Nothing,
    Conflicts(usize),
    /// To take a side of a binary file, or to say that the user's own in place of both is settled.
    Own,
    /// To delete this many markers left behind, or to say that they're the file's own.
    Markers(usize),
    /// To say that it's settled, for one with nothing left in it to answer.
    Marking,
    /// To say whether it's meant to be gone, for one that another program deleted.
    Missing,
    /// To save it and stage it, which happens by itself.
    Saving,
}

/// What reading a file gave.
pub(super) enum Read {
    Failed(SharedString),
    /// Without its sides when Git couldn't give them.
    Text(Entity<Document>, Option<ConflictDocuments>),
    Binary(Box<BinaryFile>),
}

impl ConflictFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            contents: Contents::Unread,
        }
    }

    pub fn is_unread(&self) -> bool {
        matches!(self.contents, Contents::Unread)
    }

    pub fn is_read(&self) -> bool {
        !matches!(self.contents, Contents::Unread | Contents::Reading)
    }

    pub fn text(&self) -> Option<&TextFile> {
        match &self.contents {
            Contents::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut TextFile> {
        match &mut self.contents {
            Contents::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn binary_mut(&mut self) -> Option<&mut BinaryFile> {
        match &mut self.contents {
            Contents::Binary(binary) => Some(binary),
            _ => None,
        }
    }

    /// Adds its folder when `others` include one of the same name.
    pub fn label<'a>(&self, others: impl IntoIterator<Item = &'a ConflictFile>) -> SharedString {
        let name = self.path.file_name();
        let same = others.into_iter().filter(|it| it.path.file_name() == name);
        let label = match same.count() {
            0 | 1 => name.unwrap_or_default().to_string_lossy(),
            _ => self.path.to_string_lossy(),
        };
        SharedString::from(label.into_owned())
    }

    pub fn is_settled(&self, worktree: &ShownWorktree, cx: &App) -> bool {
        let changes = worktree.changes(cx);
        // A settled file that ended up as the branch had it isn't among them.
        !(changes.file(&self.path)).is_some_and(|file| file.is_conflicted())
    }

    /// Whether each thing to answer in it has its answer. One with nothing to answer one at a time
    /// counts as one, answered once it's `settled`.
    pub fn answered(&self, settled: bool, cx: &App) -> Vec<bool> {
        let answered = self.text().map(|text| text.answered(cx));
        answered
            .filter(|answered| !answered.is_empty())
            .unwrap_or_else(|| vec![settled])
    }

    /// `None` until it's read.
    pub fn left(&self, worktree: &ShownWorktree, cx: &App) -> Option<Left> {
        if self.is_settled(worktree, cx) {
            return Some(Left::Nothing);
        }
        match &self.contents {
            Contents::Text(text) => Some(text.left(cx)),
            Contents::Binary(binary) => Some(binary.left()),
            _ => None,
        }
    }

    /// Whether some of it is the user's own, not from either side.
    pub fn has_own(&self, cx: &App) -> bool {
        match &self.contents {
            Contents::Text(text) => text.editor.read(cx).has_own_text(),
            Contents::Binary(binary) => binary.is_own(),
            _ => false,
        }
    }

    /// Follows whether Git has it as settled, once its changes are read.
    pub fn follow(&mut self, worktree: &ShownWorktree, cx: &mut App) {
        let settled = self.is_settled(worktree, cx);
        match &mut self.contents {
            Contents::Text(text) => {
                (text.editor).update(cx, |editor, cx| editor.set_conflicted(!settled, cx))
            }
            Contents::Binary(binary) => binary.settled = settled,
            _ => {}
        }
    }

    pub fn read(&mut self, worktree: &ShownWorktree, cx: &mut App) -> Task<Read> {
        self.contents = Contents::Reading;
        let key = FileKey {
            source: Source::Uncommitted,
            path: self.path.clone(),
        };
        let (opening, sides) = worktree.projects.update(cx, |projects, cx| {
            let sides = projects.open_conflict_sides(&worktree.path, &key.path, cx);
            (
                projects.open_document(worktree.path.clone(), key, cx),
                sides,
            )
        });
        cx.background_spawn(async move {
            // A failure is reported, and the conflicts show inline without the sides.
            match (opening.await, sides.await.ok()) {
                (_, Some(ConflictedFile::Binary(conflict))) => {
                    Read::Binary(Box::new(BinaryFile::new(conflict)))
                }
                (Load::Ready(Opened::Document(document)), sides) => {
                    Read::Text(document, sides.and_then(ConflictedFile::documents))
                }
                (Load::Failed(why), _) => Read::Failed(why),
                _ => Read::Failed("Git couldn't read both of its sides".into()),
            }
        })
    }

    pub fn show(
        &mut self,
        read: Read,
        worktree: &ShownWorktree,
        window: &mut Window,
        cx: &mut Context<ConflictScreen>,
    ) {
        self.contents = match read {
            Read::Failed(why) => Contents::Failed(why),
            Read::Text(document, sides) => {
                let settled = self.is_settled(worktree, cx);
                Contents::Text(TextFile::new(
                    &self.path, document, sides, settled, worktree, window, cx,
                ))
            }
            Read::Binary(mut binary) => {
                binary.settled = self.is_settled(worktree, cx);
                Contents::Binary(binary)
            }
        };
    }
}

/// Where ours comes from, then theirs.
pub(super) fn places(worktree: &ShownWorktree, cx: &App) -> Option<[SharedString; 2]> {
    let in_progress = worktree.changes(cx).in_progress.clone()?;
    Some(in_progress.sides(worktree.branch(cx).as_ref()))
}
