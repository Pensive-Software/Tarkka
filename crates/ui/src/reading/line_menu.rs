//! The right-click menu of the page's lines.

use components::{IconName, MenuAction};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Focusable as _, MouseDownEvent, Pixels, Point, Window,
};
use model::DiffLine;

use super::{
    ReadingView, WriteComment,
    lines::RowKind,
    picking::{Pick, PickedBy},
    writing::Target,
};
use crate::{
    blame::{blame_action, toggle_blame},
    editor::Row,
    popover::{self, Popover, PopoverHost},
    shortcut::shortcut,
    text_editing::Copy,
};

/// It's on the lines that are picked.
pub(super) struct LineMenu {
    /// Relative to the window.
    position: Point<Pixels>,
}

#[derive(Clone, Copy)]
enum Item {
    Comment,
    Copy,
    Blame,
}

impl PopoverHost<LineMenu> for ReadingView {
    fn popover(&mut self) -> &mut Popover<LineMenu> {
        &mut self.line_menu
    }
}

impl ReadingView {
    fn line_menu_items(&self, cx: &App) -> Vec<(MenuAction, Item)> {
        let comment = MenuAction::new(IconName::MessageSquare, "Comment");
        let copy = MenuAction::new(IconName::Copy, "Copy");
        let mut items = vec![
            (comment.keys(shortcut(&WriteComment, cx)), Item::Comment),
            (copy.keys(shortcut(&Copy, cx)), Item::Copy),
        ];
        if let Some(blame) = &self.blame {
            items.push((blame_action(blame.scope, cx), Item::Blame));
        }
        items
    }

    /// Picks the line in `row`, unless it's already picked with others.
    pub(super) fn right_click_line(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The menu takes the focus, which the page would otherwise take back.
        window.prevent_default();
        let keyboard = match &self.writing {
            Some(writing) => writing.input.focus_handle(cx),
            None => self.focus_handle.clone(),
        };
        window.focus(&keyboard, cx);
        self.close_comments(false, window, cx);
        self.close_blame_card(cx);
        if !self.picked_with_others(row) {
            self.pick_row(self.lines.rows[row].file, row, None, PickedBy::Pointer);
        }
        self.open_line_menu(event.position, window, cx);
    }

    pub(super) fn open_line_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popover(LineMenu { position }, window, cx);
    }

    fn pick_in_line_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = (self.line_menu_items(cx).get(index)).map(|(_, item)| *item);
        PopoverHost::<LineMenu>::close_popover(self, window, cx);
        match item {
            Some(Item::Comment) => match self.pick.filter(|_| self.writing.is_some()) {
                Some(pick) => self.move_writing(Target::Lines(pick), window, cx),
                None => self.write_comment(&WriteComment, window, cx),
            },
            Some(Item::Copy) => self.copy_picked(&Copy, window, cx),
            Some(Item::Blame) => {
                if let Some(blame) = &self.blame {
                    toggle_blame(blame.scope, cx);
                }
            }
            None => {}
        }
    }

    pub(super) fn copy_picked(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            return;
        }
        if let Some(text) = self.pick.and_then(|pick| self.picked_text(pick)) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The lines in `pick` and the ones folded away between them.
    fn picked_text(&self, pick: Pick) -> Option<String> {
        let texts = self.files[pick.file].texts.as_ref()?;
        let lines = self.lines.rows[self.pick_rows(pick)?].iter();
        let lines = lines.flat_map(|row| match &row.kind {
            RowKind::Code(Row::Fold { lines, .. }) => lines.clone().map(DiffLine::New).collect(),
            _ => Vec::from_iter(row.line()),
        });
        let lines: Vec<_> = lines.map(|line| texts.line(line)).collect();
        Some(lines.join("\n"))
    }

    pub(super) fn render_line_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, opened) = self.line_menu.shown()?;
        let items = self.line_menu_items(cx).into_iter();
        Some(popover::context_menu::<LineMenu, _>(
            items.map(|(action, _)| action),
            menu.position,
            opened,
            Self::pick_in_line_menu,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests;
