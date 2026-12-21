//! Moving the cursor between rows: Up and Down with the goal they keep across shorter lines, Page
//! Up and Page Down, Top, Bottom, and going to a line.

use gpui::{App, Context, Pixels, Window};
use model::Rope;
use theme::WindowTheme;

use super::{
    Editor,
    keys::{Bottom, Down, PageDown, PageUp, SelectDown, SelectUp, Top, Up},
    rows::Row,
};
use crate::text_editing::{TextEditing, movement};

/// What Up and Down aim for, kept across shorter lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goal {
    /// A character column, on lines that don't wrap.
    Column(usize),
    /// A distance from the text's left edge, on lines that wrap.
    X(Pixels),
}

impl Editor {
    /// The offset `rows` text rows away from the cursor, aiming for the goal column, or for the
    /// goal's distance from the left edge on rows that wrap.
    fn vertical(&mut self, rows: isize, window: &Window, cx: &App) -> Option<usize> {
        let text = self.text(cx)?;
        let cursor = self.selection.cursor();
        let line = text.byte_to_line(cursor);
        let lines: Vec<usize> = self.rows.iter().filter_map(Row::text_line).collect();
        let mut here = lines.iter().position(|&shown| shown == line)?;
        if let Some(mut wrapped) = self.wrapped(line, window, cx) {
            let (mut row, x) = wrapped.position(cursor);
            let x = match self.goal {
                Some(Goal::X(goal)) => goal,
                _ => x,
            };
            self.goal = Some(Goal::X(x));
            for _ in 0..rows.unsigned_abs() {
                if rows > 0 && row + 1 < wrapped.rows.count() {
                    row += 1;
                } else if rows < 0 && row > 0 {
                    row -= 1;
                } else {
                    let next = here.checked_add_signed(rows.signum());
                    let Some((at, &line)) = next.and_then(|at| Some((at, lines.get(at)?))) else {
                        return Some(if rows > 0 { text.len_bytes() } else { 0 });
                    };
                    here = at;
                    wrapped = self.wrapped(line, window, cx)?;
                    row = if rows > 0 {
                        0
                    } else {
                        wrapped.rows.count() - 1
                    };
                }
            }
            return Some(wrapped.offset_at(row, x));
        }
        let column = match self.goal {
            Some(Goal::Column(column)) => column,
            _ => movement::column(text, cursor),
        };
        self.goal = Some(Goal::Column(column));
        let target = here as isize + rows;
        if target < 0 {
            return Some(0);
        }
        match lines.get(target as usize) {
            Some(&line) => Some(movement::at_column(text, line, column)),
            None => Some(text.len_bytes()),
        }
    }

    fn move_vertically(
        &mut self,
        rows: isize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let goal = self.goal;
        let Some(offset) = self.vertical(rows, window, cx) else {
            return;
        };
        let goal = self.goal.or(goal);
        self.move_cursor(offset, select, window, cx);
        self.goal = goal;
    }

    /// Text rows that fit in the viewport, for Page Up and Page Down.
    fn page(&self, window: &Window, cx: &App) -> isize {
        let height = self.list.viewport_bounds().size.height;
        let line_height = window
            .density(cx)
            .code
            .line_height
            .to_pixels(window.rem_size());
        ((height / line_height) as isize - 1).max(1)
    }

    pub(super) fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-1, false, window, cx);
    }

    pub(super) fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(1, false, window, cx);
    }

    pub(super) fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-1, true, window, cx);
    }

    pub(super) fn select_down(
        &mut self,
        _: &SelectDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_vertically(1, true, window, cx);
    }

    pub(super) fn top(&mut self, _: &Top, window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(0, false, window, cx);
    }

    pub(super) fn bottom(&mut self, _: &Bottom, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(len) = self.text(cx).map(Rope::len_bytes) {
            self.move_cursor(len, false, window, cx);
        }
    }

    pub(super) fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-self.page(window, cx), false, window, cx);
    }

    pub(super) fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(self.page(window, cx), false, window, cx);
    }

    /// Puts the cursor at the start of `line`, counted from zero, or of the last line when the
    /// file has fewer, and scrolls to it.
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let line = line.min(text.len_lines().saturating_sub(1));
        self.move_cursor(text.line_to_byte(line), false, window, cx);
    }
}
