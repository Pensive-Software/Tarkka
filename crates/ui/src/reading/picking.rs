//! The lines a comment would go on, picked with the arrow keys or by dragging over the code.

use std::ops::RangeInclusive;

use components::{Button, ButtonStyle, DiffRow, Kbd, Picked};
use gpui::{
    AnyElement, Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window, div, prelude::*,
};
use model::DiffLine;
use theme::{ActiveTheme, Typeset, dp};

use super::{
    PickDown, PickMoreDown, PickMoreUp, PickUp, ReadingView, WriteComment, lines::Change,
    writing::Target,
};
use crate::{shortcut::shortcut, view_callback};

/// Lines of `file`, from one to the other, whichever comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pick {
    pub file: usize,
    pub from: DiffLine,
    pub to: DiffLine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PickedBy {
    /// Stepping or scrolling, which leaves it on a line nobody chose.
    #[default]
    Page,
    Keys,
    Pointer,
    /// The comment on those lines, as the list goes to it.
    List,
}

/// What the lines picked with the pointer are for, once it's let go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Drag {
    Pick,
    Comment,
}

/// The rows drawn as picked: the ones that are, and the ones a comment is being written on.
pub(super) struct Marked {
    pub picked: Option<RangeInclusive<usize>>,
    /// Whether someone chose those, rather than the page.
    pub chosen: bool,
    pub written: Option<RangeInclusive<usize>>,
}

impl Marked {
    pub fn at(&self, row: usize) -> Option<Picked> {
        let within = |rows: &Option<RangeInclusive<usize>>| {
            rows.as_ref().is_some_and(|rows| rows.contains(&row))
        };
        // While a comment is being written, only its lines stand out.
        let chosen = self.chosen && self.written.is_none();
        match (within(&self.written), within(&self.picked)) {
            (true, _) => Some(Picked::Lines),
            (false, true) if chosen => Some(Picked::Lines),
            (false, true) => Some(Picked::Next),
            (false, false) => None,
        }
    }
}

impl ReadingView {
    pub(super) fn pick_change(&mut self, change: usize) {
        let Some(Change { file, rows }) = self.lines.changes.get(change) else {
            return;
        };
        self.pick_row(*file, rows.start, None, PickedBy::Page);
    }

    /// Picks the line in `row`, or every one from the first of `more` to it when that's in `file`.
    pub(super) fn pick_row(&mut self, file: usize, row: usize, more: Option<Pick>, by: PickedBy) {
        let Some(to) = self.lines.rows[row].line() else {
            return;
        };
        let more = more.filter(|pick| pick.file == file);
        self.pick = Some(Pick {
            file,
            from: more.map_or(to, |pick| pick.from),
            to,
        });
        self.picked_by = by;
    }

    pub(super) fn picked_rows(&self) -> Option<RangeInclusive<usize>> {
        self.pick_rows(self.pick?)
    }

    pub(super) fn picked_with_others(&self, row: usize) -> bool {
        let picked = self.picked_rows().filter(|rows| rows.contains(&row));
        picked.is_some_and(|rows| rows.start() != rows.end())
    }

    pub(super) fn pick_rows(&self, pick: Pick) -> Option<RangeInclusive<usize>> {
        let row = |line| self.lines.row_of(pick.file, line);
        let (from, to) = (row(pick.from)?, row(pick.to)?);
        Some(from.min(to)..=from.max(to))
    }

    /// The first and last of the lines in `pick`, in the order the page has them.
    pub(super) fn pick_lines(&self, pick: Pick) -> Option<(DiffLine, DiffLine)> {
        let rows = self.pick_rows(pick)?;
        let line = |row: usize| self.lines.rows[row].line();
        Some((line(*rows.start())?, line(*rows.end())?))
    }

    /// Picks as many lines on as `by` says, or takes them in too.
    fn pick_by_key(&mut self, by: isize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            return self.step_comment(by, window, cx);
        }
        let here = self
            .pick
            .and_then(|pick| Some((pick.file, self.lines.row_of(pick.file, pick.to)?)));
        let Some((file, mut row)) = here else {
            return;
        };
        loop {
            let next = row.checked_add_signed(by.signum());
            let Some(next) = next.filter(|&next| next < self.lines.rows.len()) else {
                return;
            };
            row = next;
            if self.lines.rows[row].line().is_some() {
                break;
            }
        }
        let to = self.lines.rows[row].file;
        if extend && to != file {
            return;
        }
        self.pick_row(to, row, self.pick.filter(|_| extend), PickedBy::Keys);
        let changes = &self.lines.changes;
        if let Some(change) = changes.iter().position(|change| change.rows.contains(&row)) {
            self.set_current(change, cx);
        }
        self.pinned = true;
        self.scroll_to_row(row, window, cx);
        cx.notify();
    }

    /// Scrolls just enough for `row` to show with a line to spare.
    pub(super) fn scroll_to_row(&mut self, row: usize, window: &Window, cx: &mut Context<Self>) {
        self.measure(window, cx);
        let Some(band) = self.band(window, cx) else {
            return;
        };
        let lengths = self.steps(window, cx).lengths;
        let (top, bottom) = (self.geometry.top(row), self.geometry.bottom(row));
        if top < band.top + lengths.line {
            self.glide(top - lengths.header - lengths.line, window, cx);
        } else if bottom > band.bottom - lengths.line {
            self.glide(
                band.scroll + bottom - band.bottom + lengths.line,
                window,
                cx,
            );
        }
    }

    pub(super) fn pick_up(&mut self, _: &PickUp, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_by_key(-1, false, window, cx);
    }

    pub(super) fn pick_down(&mut self, _: &PickDown, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_by_key(1, false, window, cx);
    }

    pub(super) fn pick_more_up(
        &mut self,
        _: &PickMoreUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_by_key(-1, true, window, cx);
    }

    pub(super) fn pick_more_down(
        &mut self,
        _: &PickMoreDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_by_key(1, true, window, cx);
    }

    /// Moves the picked line to the first one in view, once the page has scrolled away from it.
    /// The overview has none for it to go to.
    pub(super) fn keep_pick_in_view(&mut self, window: &Window, cx: &Context<Self>) {
        let busy = self.scroll.is_gliding()
            || self.writing.is_some()
            || self.drag.is_some()
            || self.comment_list.is_open();
        let Some(band) = self.band(window, cx).filter(|_| !busy) else {
            return;
        };
        let rows = self.picked_rows();
        let shows = rows.is_some_and(|rows| {
            self.geometry.bottom(*rows.end()) > band.top
                && self.geometry.top(*rows.start()) < band.bottom
        });
        if self.reads_overview() {
            if !shows || self.picked_by == PickedBy::Page {
                self.pick = None;
            }
            return;
        }
        if shows || self.lines.rows.is_empty() {
            return;
        }
        let first = self.geometry.row_at(band.top);
        let row = (first..self.lines.rows.len())
            .take_while(|&row| self.geometry.top(row) < band.bottom)
            .find(|&row| {
                self.geometry.top(row) >= band.top && self.lines.rows[row].line().is_some()
            });
        if let Some(row) = row {
            self.pick_row(self.lines.rows[row].file, row, None, PickedBy::Page);
        }
    }

    fn press_line(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        self.close_cards(cx);
        if event.modifiers.secondary(cx) && self.link.as_ref().is_some_and(|link| link.row == row) {
            return self.follow_link(window, cx);
        }
        let file = self.lines.rows[row].file;
        if event.modifiers.shift {
            let more = match &self.writing {
                // A comment takes more lines, but doesn't move to another file.
                Some(writing) if writing.target().file() != file => return,
                Some(writing) => writing.target().pick(),
                None => self.pick.filter(|_| self.picked_by != PickedBy::Page),
            };
            self.drag = Some(Drag::Pick);
            self.pick_row(file, row, more, PickedBy::Pointer);
            return cx.notify();
        }
        let numbers = bounds.left() + self.blame_width(cx).to_pixels(window.rem_size());
        let code = numbers + DiffRow::CONTENT_START.to_pixels(window.rem_size());
        let on_number = (numbers..code).contains(&event.position.x);
        self.drag = Some(match on_number {
            true => Drag::Comment,
            false => Drag::Pick,
        });
        // The number of a line that's already picked with others comments on them all.
        if !(on_number && self.picked_with_others(row)) {
            self.pick_row(file, row, None, PickedBy::Pointer);
        }
        cx.notify();
    }

    fn drag_over(&mut self, row: usize, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(pick) = self
            .pick
            .filter(|_| self.drag.is_some() && event.dragging())
        else {
            return;
        };
        let over = &self.lines.rows[row];
        if over.file == pick.file && over.line() != Some(pick.to) {
            self.pick_row(pick.file, row, Some(pick), PickedBy::Pointer);
            cx.notify();
        }
    }

    pub(super) fn let_go(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing is written while the comments list is open.
        self.release(window, cx);
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let Some(pick) = self.pick.filter(|_| self.writing.is_some()) {
            self.move_writing(Target::Lines(pick), window, cx);
        } else if drag == Drag::Comment {
            self.write_comment(&WriteComment, window, cx);
        }
    }

    pub(super) fn pickable(
        &self,
        row: usize,
        line: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = self.layout;
        div()
            .debug_selector(|| format!("reading-row:{row}"))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    if this.layout == layout {
                        this.press_line(row, event, window, cx)
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event, window, cx| {
                    if this.layout == layout {
                        this.right_click_line(row, event, window, cx)
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event, _, cx| {
                if this.layout == layout {
                    this.drag_over(row, event, cx)
                }
            }))
            .child(line)
            .into_any_element()
    }

    /// The button at the end of the last picked line that comments on them, with how to pick
    /// more once a key has picked one.
    pub(super) fn comment_button(&self, picked: usize, cx: &Context<Self>) -> impl IntoElement {
        let key = shortcut(&WriteComment, cx);
        let button = match picked {
            1 => Button::new("comment", "Comment"),
            count => Button::new("comment", format!("Comment on {count} lines"))
                .style(ButtonStyle::Accent),
        };
        let more =
            shortcut(&PickMoreDown, cx).filter(|_| self.picked_by == PickedBy::Keys && picked == 1);
        let theme = cx.theme();
        div()
            .absolute()
            .right_3()
            .top(-dp(1.))
            .flex()
            .items_center()
            .gap_2()
            // Pressing it doesn't pick the line under it.
            .block_mouse_except_scroll()
            .font_family(theme.fonts.ui.clone())
            .typeset(cx.density().small)
            .text_color(theme.colors.text_muted)
            .children(more.map(|keys| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .bg(theme.colors.surface_app)
                    .rounded(cx.density().radius_sm)
                    .child(Kbd::new(keys))
                    .child("picks more lines")
            }))
            .child(
                button
                    .small()
                    .when_some(key, Button::shortcut)
                    .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                        this.write_comment(&WriteComment, window, cx)
                    })),
            )
    }
}
