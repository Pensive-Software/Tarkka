//! The pointer and the wheel over the text.

use gpui::{
    Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Window,
};
use theme::WindowTheme;

use super::{
    Editor,
    hover::{HOVER_DELAY, HoverHost},
};
use crate::{
    popover::PopoverHost as _,
    text_editing::{TextEditing, movement},
};

impl Editor {
    /// Goes by where lines were painted last frame.
    pub(super) fn offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        let layouts = self.layouts.borrow();
        let layout = layouts
            .iter()
            .find(|layout| position.y < layout.bounds.bottom())
            .or(layouts.last())?;
        Some(layout.offset_at(position, self.scroll_x))
    }

    /// `None` beside the text's lines, such as on a removed one. Goes by where lines were painted
    /// last frame.
    pub(super) fn offset_on_line(&self, position: Point<Pixels>) -> Option<usize> {
        let layouts = self.layouts.borrow();
        let layout = layouts
            .iter()
            .find(|layout| layout.bounds.contains(&position))?;
        Some(layout.offset_at(position, self.scroll_x))
    }

    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.clear_hover(cx);
        self.close_blame_card(cx);
        if self.link.is_some()
            && event.modifiers.secondary(cx)
            && let Some(offset) = self.source_under(event.position)
        {
            self.go_to_definition(offset, window, cx);
            return;
        }
        let Some(offset) = self.offset_at(event.position) else {
            return;
        };
        self.selecting = true;
        if event.click_count == 2
            && !event.modifiers.shift
            && let Some(text) = self.text(cx)
            && self.conflicts.blank_on(text.byte_to_line(offset)).is_none()
        {
            let start = movement::previous_word(text, movement::next(text, offset));
            let end = movement::next_word(text, start);
            self.selection.select(start..end);
            self.goal = None;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else {
            self.move_cursor(offset, event.modifiers.shift, window, cx);
        }
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting {
            if let Some(offset) = self.offset_at(event.position) {
                self.move_cursor(offset, true, window, cx);
            }
            return;
        }
        if event.pressed_button.is_some() || self.menu.key().is_some() {
            return;
        }
        self.update_link(event.position, &event.modifiers, cx);
        let Some(offset) = self.source_under(event.position) else {
            self.leave_text(cx);
            return;
        };
        let document = self.document.clone();
        if document.is_some_and(|document| self.keep_hover(&document, offset)) {
            return;
        }
        self.clear_hover(cx);
        let view = self.list.viewport_bounds();
        // In the three panes, the result's lines start a pane in.
        let left = match self.shows_panes() {
            true => view.left() + view.size.width / 3.,
            false => view.left(),
        };
        let x = event.position.x - left;
        let row = self
            .layouts
            .borrow()
            .iter()
            .find(|layout| layout.bounds.contains(&event.position))
            .map_or(0, |layout| layout.row_of(offset));
        self.hover_offset(offset, x, row, HOVER_DELAY, cx);
    }

    /// Goes by where lines were painted last frame.
    pub(super) fn source_under(&self, position: Point<Pixels>) -> Option<usize> {
        let layouts = self.layouts.borrow();
        let layout = layouts
            .iter()
            .find(|layout| layout.bounds.contains(&position))?;
        layout.source_under(position, self.scroll_x)
    }

    pub(super) fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    /// Scrolls sideways, which wrapped text never does. The wheel layer glides the text up and
    /// down.
    pub(super) fn on_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_hover(cx);
        self.close_blame_card(cx);
        self.close_popover(window, cx);
        if self.wrap.is_some() {
            return;
        }
        let line_height = window
            .density(cx)
            .code
            .line_height
            .to_pixels(window.rem_size());
        let delta = event.delta.pixel_delta(line_height);
        let sideways = if event.modifiers.shift && delta.x == Pixels::ZERO {
            delta.y
        } else {
            delta.x
        };
        if sideways != Pixels::ZERO {
            self.set_scroll_x((self.scroll_x - sideways).max(Pixels::ZERO), cx);
        }
    }

    pub(super) fn set_scroll_x(&mut self, scroll_x: Pixels, cx: &mut Context<Self>) {
        self.autoscroll = false;
        if self.scroll_x != scroll_x {
            self.scroll_x = scroll_x;
            cx.notify();
        }
    }
}
