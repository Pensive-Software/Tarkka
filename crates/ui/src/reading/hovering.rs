//! The card that shows once the pointer rests on the page's code: the problems there, and what the
//! language server says about the symbol.

use gpui::{AnyElement, Context, MouseMoveEvent, TextStyle, Window};

use super::ReadingView;
use crate::editor::{HOVER_DELAY, HoverHost, HoverState, Pointed, hang_hover};

impl HoverHost for ReadingView {
    fn hover_state(&mut self) -> &mut Option<HoverState> {
        &mut self.hover
    }
}

impl ReadingView {
    /// Goes by where lines were painted last frame.
    pub(super) fn point_at(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_link(event.position, &event.modifiers, cx);
        if event.pressed_button.is_some() || self.line_menu.key().is_some() {
            return;
        }
        let Some((at, bounds)) = self.painted.under(event.position).zip(self.bounds.get()) else {
            return self.leave_text(cx);
        };
        let (line, offset, row) = at;
        let file = self.lines.rows[line].file;
        let Some(document) = self.files[file].file.document.clone() else {
            return;
        };
        if self.keep_hover(&document, offset) {
            return;
        }
        self.clear_hover(cx);
        let at = Pointed {
            document,
            offset,
            line,
            x: event.position.x - bounds.left(),
            row,
        };
        self.hover_on(at, HOVER_DELAY, cx);
    }

    /// `element`, which draws `row`, with the card below it if that's where it shows.
    pub(super) fn hang_code_card(
        &self,
        element: AnyElement,
        row: usize,
        style: &TextStyle,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let line_height = style.line_height_in_pixels(window.rem_size());
        hang_hover(
            element,
            row,
            self.hover.as_ref(),
            line_height,
            cx.weak_entity(),
            window,
            cx,
        )
    }

    /// The sample file with problems.
    #[cfg(any(test, feature = "mocks"))]
    pub(super) fn unfinished(&self) -> Option<usize> {
        let (path, _) = model::fixtures::reading::UNFINISHED;
        let path = std::path::Path::new(path);
        (self.files.iter()).position(|file| file.file.change.path == path)
    }

    /// Closes what shows for where the pointer rests.
    pub(super) fn close_cards(&mut self, cx: &mut Context<Self>) {
        self.close_blame_card(cx);
        self.clear_hover(cx);
    }
}

#[cfg(test)]
pub(super) mod tests;
