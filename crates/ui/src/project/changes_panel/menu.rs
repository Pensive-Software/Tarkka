//! The Changes panel's menus: on an uncommitted file's row, and behind the More button on the
//! Uncommitted row.

use std::path::{Path, PathBuf};

use components::{ContextMenu, IconButton, IconName};
use gpui::{AnyElement, ClipboardItem, Context, Pixels, Point, Window, div, prelude::*};

use super::{ChangesEvent, ChangesPanel, DiscardVerb};
use crate::project::Control;
use crate::{
    popover::{self, Popover, PopoverHost},
    view_callback, view_callback_with,
};

/// The menu that's open in the Changes panel.
pub(crate) struct ChangesMenu {
    /// Where it was opened, in the window.
    position: Point<Pixels>,
    on: MenuOn,
}

enum MenuOn {
    File {
        path: PathBuf,
        /// What discarding the file does, unless Git won't set it aside now, as in a merge.
        discard: Option<DiscardVerb>,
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
    Stash,
    DiscardAll,
    Amend,
    UndoCommit,
}

impl ChangesMenu {
    fn items(&self) -> Vec<(IconName, &'static str, Item)> {
        match &self.on {
            MenuOn::File { discard, .. } => {
                let discard = discard.map(|verb| (verb.icon(), verb.name(), Item::Discard));
                let copy = (IconName::Copy, "Copy path", Item::CopyPath);
                discard.into_iter().chain([copy]).collect()
            }
            MenuOn::Uncommitted => {
                let discard = DiscardVerb::Discard.icon();
                vec![
                    (IconName::Archive, "Stash changes", Item::Stash),
                    (discard, "Discard all changes", Item::DiscardAll),
                ]
            }
            MenuOn::NewestCommit { undo } => {
                let amend = IconName::GitCommitHorizontal;
                let amend = (amend, "Amend commit…", Item::Amend);
                let undo = undo.then_some((IconName::RotateCcw, "Undo commit", Item::UndoCommit));
                [amend].into_iter().chain(undo).collect()
            }
        }
    }

    /// The file whose row it's open on, if it's on one.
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
    /// Opens the menu at `position` on the row of the uncommitted file at `path`, in place of
    /// the path that shows while the pointer rests there.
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
        self.tooltip = None;
        self.tooltip_delay = None;
        let on = MenuOn::File { path, discard };
        self.open_popover(ChangesMenu { position, on }, window, cx);
    }

    /// Opens the More button's menu at `position`, while there's something to stash or discard.
    fn open_more_menu(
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

    /// Opens the menu at `position` on the row of the branch's newest commit, while Git can
    /// amend it or take it off.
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

    /// Whether the menu is open on the newest commit, whose row stays filled meanwhile.
    pub(super) fn commit_menu_open(&self) -> bool {
        let menu = self.menu.key();
        menu.is_some_and(|menu| matches!(menu.on, MenuOn::NewestCommit { .. }))
    }

    /// Whether the menu is open on the file at `path`, whose row stays filled meanwhile.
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
            (Item::Stash, _) => self.stash(cx),
            (Item::DiscardAll, _) => {
                let changes = self.worktree.changes(cx);
                let paths = changes.uncommitted.iter().map(|file| file.path.clone());
                let paths = paths.collect();
                cx.emit(ChangesEvent::DiscardPicked(paths))
            }
            (Item::Amend, _) => {
                self.start_amend(window, cx);
            }
            (Item::UndoCommit, _) => {
                self.undo_last_commit(window, cx);
            }
            (Item::Discard | Item::CopyPath, None) => {}
        }
    }

    /// The menu at the place it was opened, drawn above every pane.
    pub(super) fn changes_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.menu.shown()?;
        let items = menu
            .items()
            .into_iter()
            .map(|(icon, label, _)| (icon, label));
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

    /// The More button on the Uncommitted row while there's something to stash or discard, which
    /// opens the menu with both. A stash's notices show on it, the palette's too.
    pub(super) fn more_button(
        &self,
        offered: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        // It stays while a stash's outcome shows, though the files are gone by then.
        let shown = offered || self.notice_on(Control::Stash, cx).is_some();
        shown.then(|| {
            let button = IconButton::new("more", IconName::Ellipsis)
                .tooltip("More")
                .busy(self.is_running(Control::Stash, cx))
                .outcome(self.notice.read(cx).tone(Control::Stash))
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.open_more_menu(window.mouse_position(), window, cx)
                }));
            self.with_notice(Control::Stash, button, cx)
        })
    }

    /// Opens the newest commit's menu with `highlighted` filled, as if its row had been
    /// right-clicked at `position` in the window.
    #[cfg(feature = "mocks")]
    pub fn show_commit_menu(
        &mut self,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_commit_menu(position, window, cx);
        self.menu.highlight(highlighted);
    }

    /// Opens the menu on the row of the uncommitted file at `path`, or the More button's with
    /// none, with `highlighted` filled, as if it had been opened at `position` in the window.
    #[cfg(feature = "mocks")]
    pub fn show_changes_menu(
        &mut self,
        path: Option<&str>,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match path {
            Some(path) => self.open_file_menu(path.into(), position, window, cx),
            None => self.open_more_menu(position, window, cx),
        }
        self.menu.highlight(highlighted);
    }
}
