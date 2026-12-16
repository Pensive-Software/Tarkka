//! A tab's right-click menu: closing it, the others, those to its right or the saved ones, and
//! copying its file's path.

use components::{ContextMenu, IconName};
use gpui::{AnyElement, App, ClipboardItem, Context, Pixels, Point, Window, div, prelude::*};

use super::{
    ProjectView,
    tabs::{Tab, TabId},
};
use crate::{
    popover::{self, Popover, PopoverHost},
    view_callback_with,
};

/// The tab the menu is open on.
pub(crate) struct TabMenu {
    /// Where it was opened, in the window.
    position: Point<Pixels>,
    tab: TabId,
}

#[derive(Clone, Copy)]
enum Item {
    Close,
    CloseOthers,
    CloseToTheRight,
    CloseSaved,
    CopyPath,
}

impl TabMenu {
    fn items(&self) -> Vec<(IconName, &'static str, Item)> {
        let mut items = vec![
            (IconName::X, "Close", Item::Close),
            (IconName::CircleX, "Close others", Item::CloseOthers),
            (
                IconName::ChevronsRight,
                "Close tabs to the right",
                Item::CloseToTheRight,
            ),
            (IconName::Check, "Close saved tabs", Item::CloseSaved),
        ];
        if let TabId::File(_) = self.tab {
            items.push((IconName::Copy, "Copy path", Item::CopyPath));
        }
        items
    }
}

impl PopoverHost<TabMenu> for ProjectView {
    fn popover(&mut self) -> &mut Popover<TabMenu> {
        &mut self.tab_menu
    }
}

impl ProjectView {
    /// Opens the menu at `position` on the tab at `index`.
    pub(super) fn open_tab_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get(index).map(Tab::id) {
            self.open_popover(TabMenu { position, tab }, window, cx);
        }
    }

    pub(super) fn pick_tab_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((item, on)) = self.tab_menu.key().and_then(|menu| {
            let item = menu.items().get(index).map(|(_, _, item)| *item)?;
            Some((item, menu.tab.clone()))
        }) else {
            return;
        };
        PopoverHost::<TabMenu>::close_popover(self, window, cx);
        let Some(at) = self.tabs.position(&on) else {
            return;
        };
        let right: Vec<TabId> = self.tabs.iter().skip(at + 1).map(Tab::id).collect();
        match item {
            Item::Close => self.close_tab(at, window, cx),
            Item::CloseOthers => self.close_tabs_by_hand(|tab, _| tab.id() != on, window, cx),
            Item::CloseToTheRight => {
                self.close_tabs_by_hand(|tab, _| right.contains(&tab.id()), window, cx)
            }
            Item::CloseSaved => self.close_tabs_by_hand(|tab, cx| !unsaved(tab, cx), window, cx),
            Item::CopyPath => {
                if let TabId::File(key) = on {
                    let path = key.path.display().to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                }
            }
        }
    }

    /// The menu at the place it was opened, drawn above every pane.
    pub(super) fn tab_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.tab_menu.shown()?;
        let items = menu
            .items()
            .into_iter()
            .map(|(icon, label, _)| (icon, label));
        let menu = ContextMenu::new(items)
            .position(menu.position)
            .opened(opened)
            .on_pick(view_callback_with(cx, Self::pick_tab_item))
            .on_close(popover::dismiss::<TabMenu, _>(cx));
        let menu = div()
            .on_action(popover::close_on_escape::<TabMenu, _>(cx))
            .child(menu);
        Some(menu.into_any_element())
    }

    /// Opens the menu on the tab at `index` with `highlighted` filled, as if it had been
    /// right-clicked at `position` in the window.
    #[cfg(feature = "mocks")]
    pub fn show_tab_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab_menu(index, position, window, cx);
        self.tab_menu.highlight(highlighted);
    }
}

fn unsaved(tab: &Tab, cx: &App) -> bool {
    match tab {
        Tab::File(file) => file.unsaved(cx),
        Tab::Item(item) => item.unsaved(cx),
    }
}
