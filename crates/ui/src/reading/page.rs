//! Draws the page of changes: the rows on screen, and the header of the file they're in over
//! them.

use std::ops::Range;

use components::{BlameMark, DiffRow, FoldRow, LineKind};
use gpui::{
    AnyElement, Context, MouseButton, Pixels, TextStyle, WeakEntity, Window, div, prelude::*,
};
use theme::{ActiveTheme, HAIRLINE, Typeset};

use super::{
    ReadingEvent, ReadingView,
    lines::{PageRow, RowKind},
    noted_bounds,
    picking::{Marked, PickedBy},
};
use crate::{
    blame::hang_card,
    editor::{self, HoverHost as _, LineStyle, STEP, Wrap, code_style, request_colors},
    view_callback,
};

/// How many rows past the ones on screen get their colors too.
const COLORED_AROUND: usize = 30;

impl ReadingView {
    pub(super) fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The top of the page would only flash by before it opens somewhere else.
        let ready = self.geometry.rows() > 0 && !self.opens_elsewhere();
        let shown = self.bounds.get().filter(|_| ready);
        let (rows, header) = match shown {
            Some(bounds) => {
                let top = self.scroll_top().max(Pixels::ZERO);
                let first = self.geometry.row_at(top);
                let last = self.geometry.row_at(top + bounds.size.height);
                self.painted.clear();
                self.color(first, last, cx);
                let rows = &self.lines.rows;
                self.follow_blame(rows[first].file..rows[last].file + 1, cx);
                let style = code_style(window, cx);
                let marked = Marked {
                    picked: self.picked_rows(),
                    chosen: self.picked_by != PickedBy::Page,
                    written: self.written_rows(),
                };
                let rows: Vec<_> = (first..=last)
                    .map(|row| self.placed_row(row, &marked, &style, window, cx))
                    .collect();
                // Over the rows, so the one under it doesn't cover it.
                let ready = self.writing.is_none() && !self.comment_list.is_open();
                let comment = marked.picked.filter(|_| ready).map(|picked| {
                    let count = picked
                        .clone()
                        .filter(|&row| self.lines.rows[row].line().is_some())
                        .count();
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(self.geometry.top(*picked.end()))
                        .child(self.comment_button(count, cx))
                        .into_any_element()
                });
                let rows = rows.into_iter().chain(comment).collect();
                // A header that just reached the top is the one over it. The overview has none.
                let reached = top + HAIRLINE;
                let header = (reached >= self.geometry.top(0)).then(|| {
                    let over = self.geometry.row_at(reached);
                    let header = self.file_title(self.lines.rows[over].file, true, window, cx);
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        // The line under the header gets no clicks, but the wheel still scrolls
                        // the page.
                        .block_mouse_except_scroll()
                        .child(header)
                });
                (rows, header)
            }
            None => (Vec::new(), None),
        };
        let bounds = self.bounds.get().unwrap_or_default();
        let overview = self.draw_overview(bounds.size, self.scroll_top(), window, cx);
        let steps = (!self.files.is_empty()).then(|| self.step_bar(window, cx));
        let height = self.page_height(bounds);
        let layout = self.layout;
        let point_at = cx.listener(move |this, event, window, cx| {
            if this.layout == layout {
                this.point_at(event, window, cx)
            }
        });
        let theme = cx.theme();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(
                div()
                    .id("reading-page")
                    .size_full()
                    // Hidden, so the wheel is this view's to glide.
                    .overflow_hidden()
                    .track_scroll(self.scroll.handle())
                    .on_scroll(cx.listener(Self::wheel))
                    .on_mouse_move(point_at)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !hovered {
                            this.link = None;
                            this.leave_text(cx)
                        }
                    }))
                    .when(self.link.is_some(), |page| page.cursor_pointer())
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w_full()
                            .h(height)
                            .font_family(theme.fonts.code.clone())
                            .typeset(cx.density().code)
                            .text_color(theme.colors.text)
                            .whitespace_nowrap()
                            .children(overview)
                            .children(rows),
                    ),
            )
            .child(noted_bounds(&self.bounds))
            .children(header)
            .children(steps)
            .children(self.comments_panel(window, cx))
            .children(self.review_form(window, cx))
            .children(self.merge_form(window, cx))
            .children(self.dropped_toasts(cx))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::let_go))
            .into_any_element()
    }

    /// Asks for the colors of the lines from row `first` to `last`, and lets go of those of files
    /// no longer on screen.
    fn color(&mut self, first: usize, last: usize, cx: &mut Context<Self>) {
        let rows = &self.lines.rows;
        let files = rows[first].file..rows[last].file + 1;
        let shown: Vec<_> = (self.files[files.clone()].iter())
            .filter_map(|file| Some(file.file.document.as_ref()?.downgrade()))
            .collect();
        let appeared = shown
            .iter()
            .filter(|document| !self.colored.contains(document));
        for document in appeared.filter_map(WeakEntity::upgrade) {
            cx.emit(ReadingEvent::Shown(document));
        }
        for document in &self.colored {
            if !shown.contains(document) {
                document
                    .update(cx, |document, _| {
                        document.release_syntax_viewport(&self.viewport)
                    })
                    .ok();
            }
        }
        let code = |rows: &[PageRow]| -> Vec<editor::Row> {
            rows.iter()
                .filter_map(|row| match &row.kind {
                    RowKind::Code(row) => Some(row.clone()),
                    _ => None,
                })
                .collect()
        };
        for file in files.clone() {
            let Some(document) = self.files[file].file.document.clone() else {
                continue;
            };
            let Range { start, end } = self.lines.rows_of(file);
            let shown = first.max(start)..(last + 1).min(end);
            let around = shown.start.saturating_sub(COLORED_AROUND).max(start)
                ..(shown.end + COLORED_AROUND).min(end);
            request_colors(
                &document,
                &self.viewport,
                &code(&rows[shown]),
                &code(&rows[around]),
                cx,
            );
        }
        self.colored = shown;
    }

    fn placed_row(
        &self,
        row: usize,
        marked: &Marked,
        style: &TextStyle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(self.geometry.top(row))
            .h(self.geometry.bottom(row) - self.geometry.top(row))
            .child(self.row(row, marked, style, window, cx))
            .into_any_element()
    }

    fn row(
        &self,
        row: usize,
        marked: &Marked,
        style: &TextStyle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let PageRow { file, kind, .. } = &self.lines.rows[row];
        let file = *file;
        let change = self.lines.changes.get(self.current);
        let change = change.filter(|_| !self.reads_overview());
        let current = change.is_some_and(|change| change.rows.contains(&row));
        match kind {
            RowKind::Header => self.file_title(file, false, window, cx),
            RowKind::Comment(id) => self
                .measurements(window, cx)
                .and_then(|measured| self.comment_card(*id, measured.width, window, cx))
                .map_or_else(|| div().into_any_element(), IntoElement::into_any_element),
            RowKind::Writing => self
                .writing_box(window, cx)
                .unwrap_or_else(|| div().into_any_element()),
            RowKind::Note(note) => {
                if let Some(blocked) = self.blocked_row(file, *note, current, window, cx) {
                    return blocked;
                }
                let theme = cx.theme();
                let note = div()
                    .font_family(theme.fonts.ui.clone())
                    .text_color(theme.colors.text_muted)
                    .child(note.sentence());
                DiffRow::new(LineKind::Context, None, note)
                    .current(current)
                    .blame(self.shows_blame(cx).then(BlameMark::default))
                    .into_any_element()
            }
            RowKind::Code(editor::Row::Fold { lines, down, up }) => {
                let layout = self.layout;
                let reveal = |lines: std::ops::Range<usize>| {
                    view_callback(cx, move |this: &mut Self, _, cx| {
                        if this.layout == layout {
                            this.reveal(file, lines.clone(), cx)
                        }
                    })
                };
                FoldRow::new(("fold", row), lines.len(), STEP)
                    .quiet()
                    .when(*down, |fold| {
                        fold.on_down(reveal(lines.start..lines.start + STEP))
                    })
                    .when(*up, |fold| fold.on_up(reveal(lines.end - STEP..lines.end)))
                    .on_all(reveal(lines.clone()))
                    .into_any_element()
            }
            RowKind::Code(code) => {
                let line_style = LineStyle {
                    viewport: &self.viewport,
                    text: style,
                    wrap: Wrap::of(settings::Scope::Everywhere, cx),
                    notes: Some((row, &self.painted)),
                    link: (self.link.as_ref())
                        .filter(|link| link.row == row)
                        .map(|link| &link.word),
                };
                let line = self.files[file]
                    .file
                    .document
                    .as_ref()
                    .and_then(|document| line_style.draw(document.read(cx), code, window, cx))
                    .map_or_else(
                        || div().into_any_element(),
                        |line| {
                            let line = line.current(current).picked(marked.at(row)).commentable();
                            let line = line.blame(self.blame_mark(row, cx));
                            self.pickable(row, line.into_any_element(), cx)
                        },
                    );
                let line = self.hang_code_card(line, row, style, window, cx);
                match &self.blame {
                    Some(blame) => hang_card(line, &blame.card, row, window, cx),
                    None => line,
                }
            }
        }
    }
}
