//! The Files panel's right-click menu: a new file in the folder clicked, or in the folder of the
//! file clicked, and copying the path of what was clicked, opening it in the file manager or
//! deleting it.

use std::path::{Path, PathBuf};

use components::{ContextMenu, IconName, MenuAction};
use gpui::{
    AnyElement, ClipboardItem, Context, Pixels, Point, SharedString, Window, div, prelude::*,
};

use super::{FilesEvent, FilesPanel};
use crate::{
    popover::{self, Popover, PopoverHost},
    view_callback_with,
};

pub(crate) struct TreeMenu {
    /// Relative to the window.
    position: Point<Pixels>,
    pub clicked: Clicked,
    open_in_file_manager: Option<SharedString>,
}

#[derive(Clone)]
pub(crate) enum Clicked {
    File(PathBuf),
    Folder(PathBuf),
    /// The space under the rows.
    Space,
}

impl Clicked {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::File(path) | Self::Folder(path) => Some(path),
            Self::Space => None,
        }
    }

    /// Where a new file goes.
    fn folder(&self) -> &Path {
        match self {
            Self::File(path) => path.parent().unwrap_or(Path::new("")),
            Self::Folder(path) => path,
            Self::Space => Path::new(""),
        }
    }
}

#[derive(Clone, Copy)]
enum Item {
    NewFile,
    CopyPath,
    OpenInFileManager,
    Delete,
}

impl TreeMenu {
    fn items(&self) -> Vec<(IconName, SharedString, Item)> {
        let mut items = vec![(IconName::File, "New file".into(), Item::NewFile)];
        if self.clicked.path().is_some() {
            items.push((IconName::Copy, "Copy path".into(), Item::CopyPath));
        }
        let open = |label| (IconName::FolderOpen, label, Item::OpenInFileManager);
        items.extend(self.open_in_file_manager.clone().map(open));
        if self.clicked.path().is_some() {
            items.push((IconName::Trash2, "Delete".into(), Item::Delete));
        }
        items
    }
}

impl PopoverHost<TreeMenu> for FilesPanel {
    fn popover(&mut self) -> &mut Popover<TreeMenu> {
        &mut self.menu
    }
}

impl FilesPanel {
    pub(super) fn open_tree_menu(
        &mut self,
        clicked: Clicked,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = |path| self.worktree.open_in_file_manager_label(path, cx);
        let menu = TreeMenu {
            open_in_file_manager: clicked.path().and_then(label),
            position,
            clicked,
        };
        self.open_popover(menu, window, cx);
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((item, clicked)) = self.menu.key().and_then(|menu| {
            let item = menu.items().get(index).map(|(_, _, item)| *item)?;
            Some((item, menu.clicked.clone()))
        }) else {
            return;
        };
        PopoverHost::<TreeMenu>::close_popover(self, window, cx);
        match item {
            Item::NewFile => self.new_file_in(clicked.folder().to_path_buf(), window, cx),
            Item::CopyPath => {
                if let Some(path) = clicked.path() {
                    let path = path.display().to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                }
            }
            Item::OpenInFileManager => {
                if let Some(path) = clicked.path() {
                    self.worktree.open_in_file_manager(path, cx);
                }
            }
            Item::Delete => {
                if let Some(path) = clicked.path() {
                    cx.emit(FilesEvent::DeletePicked(path.to_path_buf()));
                }
            }
        }
    }

    pub(super) fn tree_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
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
            .on_pick(view_callback_with(cx, Self::pick))
            .on_close(popover::dismiss::<TreeMenu, _>(cx));
        let menu = div()
            .on_action(popover::close_on_escape::<TreeMenu, _>(cx))
            .child(menu);
        Some(menu.into_any_element())
    }
}
