//! The Changes panel's menus: on an uncommitted file's row, and behind the More button on the
//! Uncommitted row.

use std::path::{Path, PathBuf};

use components::{ContextMenu, IconButton, IconName, MenuAction};
use gpui::{
    AnyElement, ClipboardItem, Context, Pixels, Point, SharedString, Window, div, prelude::*,
};

use super::{ChangesEvent, ChangesPanel, DiscardVerb, hovered::PathTip};
use crate::project::Control;
use crate::{
    popover::{self, Popover, PopoverHost},
    view_callback, view_callback_with,
};

pub(crate) struct ChangesMenu {
    /// Relative to the window.
    position: Point<Pixels>,
    on: MenuOn,
}

enum MenuOn {
    File {
        path: PathBuf,
        /// What discarding the file does, unless Git won't set it aside now, as in a merge.
        discard: Option<DiscardVerb>,
        open_in_file_manager: Option<SharedString>,
        /// Not offered for a new file, which `discard` deletes when it's offered.
        delete: bool,
    },
    /// The More button, for every uncommitted file.
    Uncommitted,
    /// The row of the branch's newest commit.
    NewestCommit {
        /// Whether it can be undone, which a merge can't.
        undo: bool,
    },
}

#[derive(Clone, Copy)]
enum Item {
    Discard,
    CopyPath,
    OpenInFileManager,
    Delete,
    Stash,
    DiscardAll,
    Amend,
    UndoCommit,
}

impl ChangesMenu {
    fn items(&self) -> Vec<(IconName, SharedString, Item)> {
        match &self.on {
            MenuOn::File {
                discard,
                open_in_file_manager,
                delete,
                ..
            } => {
                let discard = discard.map(|verb| (verb.icon(), verb.name().into(), Item::Discard));
                let copy = (IconName::Copy, "Copy path".into(), Item::CopyPath);
                let open = |label| (IconName::FolderOpen, label, Item::OpenInFileManager);
                let open = open_in_file_manager.clone().map(open);
                let delete = delete.then(|| (IconName::Trash2, "Delete".into(), Item::Delete));
                let items = discard.into_iter().chain([copy]);
                items.chain(open).chain(delete).collect()
            }
            MenuOn::Uncommitted => {
                let discard = DiscardVerb::Discard.icon();
                vec![
                    (IconName::Archive, "Stash changes".into(), Item::Stash),
                    (discard, "Discard all changes".into(), Item::DiscardAll),
                ]
            }
            MenuOn::NewestCommit { undo } => {
                let amend = IconName::GitCommitHorizontal;
                let amend = (amend, "Amend commit…".into(), Item::Amend);
                let undo =
                    undo.then(|| (IconName::RotateCcw, "Undo commit".into(), Item::UndoCommit));
                [amend].into_iter().chain(undo).collect()
            }
        }
    }

    fn file(&self) -> Option<&Path> {
        match &self.on {
            MenuOn::File { path, .. } => Some(path),
            MenuOn::Uncommitted | MenuOn::NewestCommit { .. } => None,
        }
    }
}

impl PopoverHost<ChangesMenu> for ChangesPanel {
    fn popover(&mut self) -> &mut Popover<ChangesMenu> {
        &mut self.menu
    }
}

impl ChangesPanel {
    /// Takes the place of the path that shows while the pointer rests on the row.
    pub(super) fn open_file_menu(
        &mut self,
        path: PathBuf,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changes = self.worktree.changes(cx);
        let Some(file) = changes.file(&path) else {
            return;
        };
        let discard = changes.offers_stash().then(|| DiscardVerb::of(file));
        self.hovered.set_path(PathTip::Dismissed);
        let on = MenuOn::File {
            open_in_file_manager: self.worktree.open_in_file_manager_label(&path, cx),
            delete: !file.is_new() && self.worktree.is_on_disk(&path, cx),
            path,
            discard,
        };
        self.open_popover(ChangesMenu { position, on }, window, cx);
    }

    pub(super) fn open_more_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.worktree.changes(cx).offers_stash() {
            let on = MenuOn::Uncommitted;
            self.open_popover(ChangesMenu { position, on }, window, cx);
        }
    }

    pub(super) fn open_commit_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rewritable(cx).is_some() {
            let undo = self.worktree.changes(cx).can_undo_commit();
            let on = MenuOn::NewestCommit { undo };
            self.open_popover(ChangesMenu { position, on }, window, cx);
        }
    }

    /// The row stays filled meanwhile.
    pub(super) fn commit_menu_open(&self) -> bool {
        let menu = self.menu.key();
        menu.is_some_and(|menu| matches!(menu.on, MenuOn::NewestCommit { .. }))
    }

    /// The row stays filled meanwhile.
    pub(super) fn file_menu_on(&self, path: &Path) -> bool {
        let menu = self.menu.key();
        menu.is_some_and(|menu| menu.file() == Some(path))
    }

    fn pick_changes_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((item, path)) = self.menu.key().and_then(|menu| {
            let item = menu.items().get(index).map(|(_, _, item)| *item)?;
            Some((item, menu.file().map(Path::to_path_buf)))
        }) else {
            return;
        };
        PopoverHost::<ChangesMenu>::close_popover(self, window, cx);
        match (item, path) {
            (Item::Discard, Some(path)) => cx.emit(ChangesEvent::DiscardPicked(vec![path])),
            (Item::CopyPath, Some(path)) => {
                let path = path.display().to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(path));
            }
            (Item::OpenInFileManager, Some(path)) => self.worktree.open_in_file_manager(&path, cx),
            (Item::Delete, Some(path)) => cx.emit(ChangesEvent::DeletePicked(path)),
            (Item::Stash, _) => self.stash(window, cx),
            (Item::DiscardAll, _) => cx.emit(ChangesEvent::DiscardAllPicked),
            (Item::Amend, _) => {
                self.start_amend(window, cx);
            }
            (Item::UndoCommit, _) => {
                self.undo_last_commit(window, cx);
            }
            (Item::Discard | Item::CopyPath | Item::OpenInFileManager | Item::Delete, None) => {}
        }
    }

    pub(super) fn changes_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.menu.shown()?;
        let items = menu.items().into_iter().map(|(icon, label, item)| {
            let action = MenuAction::new(icon, label);
            match item {
                Item::Delete => action.divided(),
                _ => action,
            }
        });
        let menu = ContextMenu::new(items)
            .position(menu.position)
            .opened(opened)
            .on_pick(view_callback_with(cx, Self::pick_changes_menu))
            .on_close(popover::dismiss::<ChangesMenu, _>(cx));
        let menu = div()
            .on_action(popover::close_on_escape::<ChangesMenu, _>(cx))
            .child(menu);
        Some(menu.into_any_element())
    }

    /// A stash's notices show on it, the palette's too.
    pub(super) fn more_button(
        &self,
        offered: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.is_shown(Control::Stash, offered, cx).then(|| {
            let button = IconButton::new("more", IconName::Ellipsis)
                .tooltip("More")
                .busy(self.worktree.is_running(Control::Stash, cx))
                .outcome(self.notice.read(cx).tone(Control::Stash))
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.open_more_menu(window.mouse_position(), window, cx)
                }));
            self.with_notice(Control::Stash, button, cx)
        })
    }
}
