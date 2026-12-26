//! The row of the timeline under the pointer, and the path that shows under a file's once the
//! pointer rests on it.

use std::{
    cell::{Ref, RefCell},
    rc::Rc,
    time::Duration,
};

use components::COPIED_FOR;
use gpui::{ClipboardItem, ClipboardKind, Context, SharedString, Task, Window};
use model::FileKey;

use super::ChangesPanel;
use crate::{clear_after, while_drawn::keep_while_drawn};

/// How long the pointer rests on a file before its path shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

pub(super) enum Hovered {
    Commit(SharedString),
    File { key: FileKey, path: PathTip },
}

/// The path under a file's row.
pub(super) enum PathTip {
    Waiting {
        _shows: Task<()>,
    },
    Shown,
    /// Says it was copied, until it goes back to the path.
    Copied {
        _over: Task<()>,
    },
    /// The row's menu took its place.
    Dismissed,
}

/// Empty once the panel isn't drawn, since no row hears the pointer leave then.
#[derive(Clone, Default)]
pub(super) struct HoveredRow(Rc<RefCell<Option<Hovered>>>);

struct ForgetOnDrop(HoveredRow);

impl Drop for ForgetOnDrop {
    fn drop(&mut self) {
        self.0.clear();
    }
}

impl HoveredRow {
    pub(super) fn keep_while_drawn(&self, window: &mut Window) {
        keep_while_drawn("hovered-row", window, |kept| {
            kept.unwrap_or_else(|| ForgetOnDrop(self.clone()))
        });
    }

    pub(super) fn is_commit(&self, sha: &SharedString) -> bool {
        matches!(&*self.0.borrow(), Some(Hovered::Commit(on)) if on == sha)
    }

    /// `None` while the pointer isn't on the row of the file at `key`.
    pub(super) fn path_under(&self, key: &FileKey) -> Option<Ref<'_, PathTip>> {
        Ref::filter_map(self.0.borrow(), |hovered| match hovered {
            Some(Hovered::File { key: on, path }) if on == key => Some(path),
            _ => None,
        })
        .ok()
    }

    /// The file whose path shows, or was copied a moment ago.
    fn file_shown(&self) -> Option<FileKey> {
        match &*self.0.borrow() {
            Some(Hovered::File {
                key,
                path: PathTip::Shown | PathTip::Copied { .. },
            }) => Some(key.clone()),
            _ => None,
        }
    }

    pub(super) fn set(&self, hovered: Hovered) {
        self.0.replace(Some(hovered));
    }

    pub(super) fn set_path(&self, to: PathTip) {
        if let Some(Hovered::File { path, .. }) = &mut *self.0.borrow_mut() {
            *path = to;
        }
    }

    fn clear(&self) {
        self.0.take();
    }
}

impl ChangesPanel {
    /// The row the pointer left can say so after the one it's on now does, here and in
    /// [`Self::hover_file`].
    pub(super) fn hover_commit(
        &mut self,
        sha: SharedString,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        if hovered {
            self.hovered.set(Hovered::Commit(sha));
        } else if self.hovered.is_commit(&sha) {
            self.hovered.clear();
        }
        cx.notify();
    }

    pub(super) fn hover_file(&mut self, key: FileKey, hovered: bool, cx: &mut Context<Self>) {
        if hovered && self.hovered.file_shown().as_ref() != Some(&key) {
            let shows = |this: &mut Self| this.hovered.set_path(PathTip::Shown);
            let path = PathTip::Waiting {
                _shows: clear_after(TOOLTIP_DELAY, shows, cx),
            };
            self.hovered.set(Hovered::File { key, path });
        } else if !hovered && self.hovered.path_under(&key).is_some() {
            self.hovered.clear();
        }
        cx.notify();
    }

    /// Returns whether a path showed.
    pub(crate) fn copy_path(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = self.hovered.file_shown();
        let Some(file) = shown.and_then(|key| self.worktree.file(&key, cx)) else {
            return false;
        };
        cx.write_clipboard(
            ClipboardKind::Standard,
            ClipboardItem::new_string(file.path.display().to_string()),
        );
        let over = |this: &mut Self| this.hovered.set_path(PathTip::Shown);
        self.hovered.set_path(PathTip::Copied {
            _over: clear_after(COPIED_FOR, over, cx),
        });
        cx.notify();
        true
    }
}
