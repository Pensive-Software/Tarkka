//! A line of a document's diff to read rather than edit, drawn as the editor draws it, for a page
//! that shows many documents at once.

use std::ops::Range;

use components::{DiffRow, LineKind};
use gpui::{App, Entity, Hsla, Pixels, TextStyle, Window};
use model::{Document, DocumentSide, SyntaxViewport, changed_words};
use theme::ActiveTheme;

use super::{
    display_line::{DisplayLine, Underlines, runs},
    line::{LineElement, wrapped_line},
    rows::Row,
    syntax::{foregrounds, source_ranges},
    wrap::Wrap,
};
use crate::text_editing::movement;

type Fills = Vec<(Range<usize>, Hsla)>;

fn filled(words: Vec<Range<usize>>, fill: Hsla) -> Fills {
    words.into_iter().map(|range| (range, fill)).collect()
}

/// The words of `text`, a line of the new text, that aren't in the committed line `pair` it
/// replaced.
pub(super) fn added_words(document: &Document, text: &str, pair: usize, fill: Hsla) -> Fills {
    filled(changed_words(document.base_line(pair), text).1, fill)
}

/// The words of committed line `line` that aren't in line `pair` of the new text, which replaced
/// it.
pub(super) fn removed_words(document: &Document, line: usize, pair: usize, fill: Hsla) -> Fills {
    if pair >= document.text().len_lines() {
        return Vec::new();
    }
    let replaced_by = movement::line(document.text(), pair).1;
    filled(
        changed_words(document.base_line(line), &replaced_by).0,
        fill,
    )
}

/// The text of `row` and where it is in its side of `document`, if it's a line.
fn text_of(document: &Document, row: &Row) -> Option<(DocumentSide, usize, String)> {
    match row {
        Row::Line { line, .. } => {
            let (start, text) = movement::line(document.text(), *line);
            Some((DocumentSide::New, start, text))
        }
        Row::Removed { line, .. } => {
            let start = document.base_line_range(*line).unwrap_or_default().start;
            let text = document.base_line(*line).to_owned();
            Some((DocumentSide::Base, start, text))
        }
        _ => None,
    }
}

/// How lines are drawn, which is the same for all of a page's.
#[derive(Clone, Copy)]
pub(crate) struct LineStyle<'a> {
    pub viewport: &'a SyntaxViewport,
    /// From `code_style`.
    pub text: &'a TextStyle,
    pub wrap: Option<Wrap>,
}

impl LineStyle<'_> {
    /// Draws `row` of `document`, or `None` when it isn't a line.
    pub fn draw(&self, document: &Document, row: &Row, cx: &App) -> Option<DiffRow> {
        let colors = &cx.theme().colors;
        let (side, start, text) = text_of(document, row)?;
        let (kind, number) = match row {
            Row::Line { line, added, .. } => {
                let kind = match added {
                    true => LineKind::Added,
                    false => LineKind::Context,
                };
                (kind, Some(line + 1))
            }
            _ => (LineKind::Removed, None),
        };
        let words = match (row, kind.word_fill(colors)) {
            (
                Row::Line {
                    pair: Some(pair), ..
                },
                Some(fill),
            ) => added_words(document, &text, *pair, fill),
            (
                Row::Removed {
                    line,
                    pair: Some(pair),
                },
                Some(fill),
            ) => removed_words(document, *line, *pair, fill),
            _ => Vec::new(),
        };
        let spans = document.syntax_spans(self.viewport, side);
        let colored = foregrounds(spans, start, &text, &colors.syntax);
        let base = self.text.to_run(text.len());
        let styles = runs(&text, base, &colored, &words, Underlines::default());
        let element = LineElement {
            display: DisplayLine::compose(start, text, styles, &[]).into(),
            fills: Vec::new(),
            scroll_x: Pixels::ZERO,
            wrap: self.wrap.map(|wrap| wrap.indent),
            interaction: None,
        };
        let marks = self.wrap.is_some_and(|wrap| wrap.marks);
        Some(DiffRow::new(kind, number, element).marks(marks))
    }
}

/// How many rows `row` of `document` takes when it wraps `width` wide in `style`.
pub(crate) fn line_rows(
    document: &Document,
    row: &Row,
    (wrap, width): (Wrap, Pixels),
    style: &TextStyle,
    window: &Window,
) -> usize {
    let Some((_, start, text)) = text_of(document, row) else {
        return 1;
    };
    let base = style.to_run(text.len());
    let display = DisplayLine::compose(start, text, vec![base], &[]);
    let wrapped = wrapped_line(display.into(), Some((wrap.indent, width)), style, window);
    wrapped.rows.count()
}

/// Asks `document` for the colors of the `shown` rows, and of the rows `around` them when any of
/// those are missing.
pub(crate) fn request_colors(
    document: &Entity<Document>,
    viewport: &SyntaxViewport,
    shown: &[Row],
    around: &[Row],
    cx: &mut App,
) {
    let read = document.read(cx);
    let wanted: Vec<_> = [DocumentSide::Base, DocumentSide::New]
        .into_iter()
        .filter_map(|side| {
            let ranges = |rows| source_ranges(read, side, rows);
            let shown = ranges(shown);
            read.syntax_viewport_needs(viewport, side, &shown).then(|| {
                let wanted = match shown.is_empty() {
                    true => shown,
                    false => ranges(around),
                };
                (side, wanted)
            })
        })
        .collect();
    if wanted.is_empty() {
        return;
    }
    let viewport = viewport.clone();
    let document = document.clone();
    cx.defer(move |cx| {
        document.update(cx, |document, cx| {
            for (side, ranges) in wanted {
                // The text may have changed since, and the next frame asks again.
                document
                    .request_viewport_syntax(&viewport, side, ranges, cx)
                    .ok();
            }
        });
    });
}
