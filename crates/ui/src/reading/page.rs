//! Draws the page of changes: the rows on screen, and the header of the file they're in over
//! them.

use std::{ops::Range, path::Path};

use components::{DiffRow, DiffStat, FadeText, FileIcon, FoldRow, LineKind};
use gpui::{AnyElement, App, Context, MouseButton, Pixels, TextStyle, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, Typeset};

use super::{
    ReadingView,
    lines::{Body, PageRow, RowKind},
    measure::header_height,
    noted_bounds,
    picking::{Marked, PickedBy},
};
use crate::{
    editor::{self, LineStyle, STEP, Wrap, code_style, request_colors},
    view_callback,
};

/// How many rows past the ones on screen get their colors too.
const COLORED_AROUND: usize = 30;

impl ReadingView {
    pub(super) fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.bounds.get().filter(|_| self.geometry.rows() > 0);
        let (rows, header) = match shown {
            Some(bounds) => {
                let top = self.scroll_top().max(Pixels::ZERO);
                let first = self.geometry.row_at(top);
                let last = self.geometry.row_at(top + bounds.size.height);
                self.color(first, last, cx);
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
                // A header that just reached the top is the one over it.
                let over = self.geometry.row_at(top + HAIRLINE);
                let header = self.file_header(self.lines.rows[over].file, cx);
                (
                    rows,
                    Some(div().absolute().top_0().left_0().right_0().child(header)),
                )
            }
            None => (Vec::new(), None),
        };
        // Room under the last file for its first change to land where the others do.
        let height =
            self.geometry.height() + shown.map_or(Pixels::ZERO, |bounds| bounds.size.height * 0.75);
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
                            .children(rows),
                    ),
            )
            .child(noted_bounds(&self.bounds))
            .children(header)
            .child(self.step_bar(window, cx))
            .children(self.comments_panel(window, cx))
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
        for file in self.colored.clone().filter(|file| !files.contains(file)) {
            if let Some(document) = &self.files[file].file.document {
                document.update(cx, |document, _| {
                    document.release_syntax_viewport(&self.viewport)
                });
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
        self.colored = files;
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
        let current = change.is_some_and(|change| change.rows.contains(&row));
        match kind {
            RowKind::Header => self.file_header(file, cx),
            RowKind::Comment(id) => self
                .measurements(window, cx)
                .and_then(|measured| self.comment_card(*id, measured.width, cx))
                .map_or_else(|| div().into_any_element(), IntoElement::into_any_element),
            RowKind::Writing => self
                .writing_box(window, cx)
                .unwrap_or_else(|| div().into_any_element()),
            RowKind::Note(note) => {
                let theme = cx.theme();
                let note = div()
                    .font_family(theme.fonts.ui.clone())
                    .text_color(theme.colors.text_muted)
                    .child(note.sentence());
                DiffRow::new(LineKind::Context, None, note)
                    .current(current)
                    .into_any_element()
            }
            RowKind::Code(editor::Row::Fold { lines, down, up }) => {
                let reveal = |lines: std::ops::Range<usize>| {
                    view_callback(cx, move |this: &mut Self, _, cx| {
                        this.reveal(file, lines.clone(), cx)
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
                let style = LineStyle {
                    viewport: &self.viewport,
                    text: style,
                    wrap: Wrap::of(settings::Scope::Everywhere, cx),
                };
                self.files[file]
                    .file
                    .document
                    .as_ref()
                    .and_then(|document| style.draw(document.read(cx), code, cx))
                    .map_or_else(
                        || div().into_any_element(),
                        |line| {
                            let line = line.current(current).picked(marked.at(row)).commentable();
                            self.pickable(row, line.into_any_element(), cx)
                        },
                    )
            }
        }
    }

    /// The bar over a file's lines: what it's called, where it is and how much of it changed.
    fn file_header(&self, file: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let change = &self.files[file].file.change;
        let folder = |path: &Path| match path.parent() {
            Some(folder) if folder != Path::new("") => folder.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        let place = match &change.renamed_from {
            Some(from) => format!("from {}", from.display()),
            None => folder(&change.path),
        };
        let name = change.name();
        let (added, removed) = match &self.files[file].body {
            Body::Note(_) => (0, 0),
            Body::Code(_) => (change.added, change.removed),
        };
        div()
            .debug_selector(|| format!("reading-file:{name}"))
            .flex()
            .items_center()
            .gap_2()
            .h(header_height(density))
            .px(density.row_padding)
            .bg(colors.surface_raised)
            .border_y_1()
            .border_color(colors.border)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .whitespace_nowrap()
            .child(FileIcon::file(&name))
            .child(
                div()
                    .flex_none()
                    .text_color(colors.text_strong)
                    .when(change.status() == model::FileStatus::Deleted, |name| {
                        name.line_through()
                    })
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(colors.text_muted)
                    .child(FadeText::new(place)),
            )
            .child(DiffStat::new(added, removed))
            .into_any_element()
    }
}
