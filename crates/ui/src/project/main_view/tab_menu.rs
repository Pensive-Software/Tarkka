//! A tab's right-click menu: closing it, the others, those to its right or the saved ones,
//! splitting the main view on it or moving it to the other half, and copying its file's path.

use components::{ContextMenu, IconName, MenuAction};
use gpui::{AnyElement, App, ClipboardItem, Context, Pixels, Point, Window, div, prelude::*};

use super::{
    split::Side,
    tabs::{Tab, TabId},
};
use crate::project::ProjectView;
use crate::{
    popover::{self, Popover, PopoverHost},
    view_callback_with,
};

/// The tab the menu is open on.
pub(crate) struct TabMenu {
    /// Where it was opened, in the window.
    position: Point<Pixels>,
    tab: TabId,
    /// Whether the main view is split, so the tab can move to the other half rather than split it.
    split: bool,
    /// Whether it's the only tab in its half, which has nothing left to split from.
    alone: bool,
}

#[derive(Clone, Copy)]
enum Item {
    Close,
    CloseOthers,
    CloseToTheRight,
    CloseSaved,
    SplitRight,
    SplitDown,
    MoveToTheOtherHalf,
    CopyPath,
}

impl TabMenu {
    fn items(&self) -> Vec<(MenuAction, Item)> {
        let action = MenuAction::new;
        let mut items = vec![
            (action(IconName::X, "Close"), Item::Close),
            (action(IconName::CircleX, "Close others"), Item::CloseOthers),
            (
                action(IconName::ChevronsRight, "Close tabs to the right"),
                Item::CloseToTheRight,
            ),
            (
                action(IconName::Check, "Close saved tabs"),
                Item::CloseSaved,
            ),
        ];
        let splits = !self.alone;
        if self.split {
            items.push((
                action(IconName::ArrowRightLeft, "Move to the other half").divided(),
                Item::MoveToTheOtherHalf,
            ));
        } else {
            items.push((
                action(IconName::Columns2, "Split right")
                    .enabled(splits)
                    .divided(),
                Item::SplitRight,
            ));
            items.push((
                action(IconName::Rows2, "Split down").enabled(splits),
                Item::SplitDown,
            ));
        }
        if let TabId::File(_) = self.tab {
            items.push((
                action(IconName::Copy, "Copy path").divided(),
                Item::CopyPath,
            ));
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
    pub(in crate::project) fn open_tab_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.half.tabs.get(index).map(Tab::id) {
            let menu = TabMenu {
                position,
                tab,
                split: self.is_split(),
                alone: self.half.tabs.len() == 1,
            };
            self.open_popover(menu, window, cx);
        }
    }

    pub(in crate::project) fn pick_tab_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((item, on)) = self.tab_menu.key().and_then(|menu| {
            let item = menu.items().get(index).map(|(_, item)| *item)?;
            Some((item, menu.tab.clone()))
        }) else {
            return;
        };
        PopoverHost::<TabMenu>::close_popover(self, window, cx);
        let Some(at) = self.half.tabs.position(&on) else {
            return;
        };
        let right: Vec<TabId> = self.half.tabs.iter().skip(at + 1).map(Tab::id).collect();
        match item {
            Item::Close => self.close_tab(at, window, cx),
            Item::CloseOthers => self.close_tabs_by_hand(|tab, _| tab.id() != on, window, cx),
            Item::CloseToTheRight => {
                self.close_tabs_by_hand(|tab, _| right.contains(&tab.id()), window, cx)
            }
            Item::CloseSaved => self.close_tabs_by_hand(|tab, cx| !unsaved(tab, cx), window, cx),
            Item::SplitRight => self.split_tab(at, Side::Right, window, cx),
            Item::SplitDown => self.split_tab(at, Side::Bottom, window, cx),
            Item::MoveToTheOtherHalf => self.move_to_other_half(at, None, window, cx),
            Item::CopyPath => {
                if let TabId::File(key) = on {
                    let path = key.path.display().to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                }
            }
        }
    }

    /// The menu at the place it was opened, drawn above every pane.
    pub(in crate::project) fn tab_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.tab_menu.shown()?;
        let actions = menu.items().into_iter().map(|(action, _)| action);
        let menu = ContextMenu::new(actions)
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
