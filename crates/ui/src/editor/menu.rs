//! The editor's right-click menu.

use components::{IconName, MenuAction};
use gpui::{AnyElement, App, Context, MouseDownEvent, Pixels, Point, Window};

use super::{Editor, HoverHost as _};
use crate::{
    blame::{blame_action, toggle_blame},
    popover::{self, Popover, PopoverHost},
    shortcut::shortcut,
    text_editing::{self, Copy, Cut, Paste, TextEditing},
};

pub(super) struct CodeMenu {
    /// Relative to the window.
    position: Point<Pixels>,
}

#[derive(Clone, Copy)]
enum Item {
    Cut,
    Copy,
    Paste,
    Blame,
}

impl PopoverHost<CodeMenu> for Editor {
    fn popover(&mut self) -> &mut Popover<CodeMenu> {
        &mut self.menu
    }
}

impl Editor {
    fn menu_items(&self, cx: &App) -> Vec<(MenuAction, Item)> {
        let selected = !self.selection.range.is_empty();
        let editable = self.editable(cx);
        let cut = MenuAction::new(IconName::Scissors, "Cut")
            .enabled(selected && editable)
            .keys(shortcut(&Cut, cx));
        let copy = MenuAction::new(IconName::Copy, "Copy")
            .enabled(selected)
            .keys(shortcut(&Copy, cx));
        let paste = MenuAction::new(IconName::ClipboardPaste, "Paste")
            .enabled(editable)
            .keys(shortcut(&Paste, cx));
        let mut items = vec![(cut, Item::Cut), (copy, Item::Copy), (paste, Item::Paste)];
        if self.can_blame(cx) {
            items.push((blame_action(self.scope, cx), Item::Blame));
        }
        items
    }

    /// Moves the cursor to the text that was clicked, unless it's selected.
    pub(super) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The menu takes the focus, which the editor would otherwise take back.
        window.prevent_default();
        window.focus(&self.focus_handle, cx);
        self.clear_hover(cx);
        self.close_blame_card(cx);
        let selected = self.selection.range.start..=self.selection.range.end;
        let clicked = self.offset_on_line(event.position);
        if let Some(offset) = clicked.filter(|offset| !selected.contains(offset)) {
            self.move_cursor(offset, false, window, cx);
        }
        self.open_menu(event.position, window, cx);
    }

    pub(super) fn open_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popover(CodeMenu { position }, window, cx);
    }

    fn pick_in_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = self.menu_items(cx).get(index).map(|(_, item)| *item);
        self.close_popover(window, cx);
        match item {
            Some(Item::Cut) => text_editing::cut(self, &Cut, window, cx),
            Some(Item::Copy) => text_editing::copy(self, &Copy, window, cx),
            Some(Item::Paste) => text_editing::paste(self, &Paste, window, cx),
            Some(Item::Blame) => toggle_blame(self.scope, cx),
            None => {}
        }
    }

    pub(super) fn render_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.menu.shown()?;
        let actions = self.menu_items(cx).into_iter().map(|(action, _)| action);
        Some(popover::context_menu(
            actions,
            menu.position,
            opened,
            Self::pick_in_menu,
            cx,
        ))
    }
}
