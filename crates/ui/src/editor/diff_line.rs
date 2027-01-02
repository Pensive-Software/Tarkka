//! A line of a document's diff to read rather than edit, drawn as the editor draws it, for a page
//! that shows many documents at once.

use std::ops::Range;

use components::{DiffRow, LineKind};
use gpui::{App, Entity, Hsla, Pixels, TextStyle, Window};
use model::{Document, DocumentSide, SyntaxViewport, changed_words};
use theme::ActiveTheme;

use super::{
    display_line::{DisplayLine, Underlines, local_range, runs},
    line::{LineElement, PaintedLines, wrapped_line},
    render::{hints, problems},
    rows::Row,
    syntax::{foregrounds, source_ranges, text_covering},
    wrap::Wrap,
};
use crate::text_editing::movement;

type Fills = Vec<(Range<usize>, Hsla)>;

fn filled(words: Vec<Range<usize>>, fill: Hsla) -> Fills {
    words.into_iter().map(|range| (range, fill)).collect()
}

/// `text` is a line of the new text, and `pair` the committed line it replaced.
pub(super) fn added_words(document: &Document, text: &str, pair: usize, fill: Hsla) -> Fills {
    filled(changed_words(document.base_line(pair), text).1, fill)
}

/// `line` is a committed line, and `pair` the line of the new text that replaced it.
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

/// `None` when it isn't a line.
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

/// Shared by all of a page's lines.
#[derive(Clone, Copy)]
pub(crate) struct LineStyle<'a> {
    pub viewport: &'a SyntaxViewport,
    /// From `code_style`.
    pub text: &'a TextStyle,
    pub wrap: Option<Wrap>,
    /// The row it draws in a page, and what notes where the document's text is painted there, for
    /// the page to find what's under the pointer.
    pub notes: Option<(usize, &'a PaintedLines)>,
    /// What's underlined in the document's text, as a click goes to its definition.
    pub link: Option<&'a Range<usize>>,
}

impl LineStyle<'_> {
    /// `None` when `row` isn't a line.
    pub fn draw(
        &self,
        document: &Document,
        row: &Row,
        window: &Window,
        cx: &App,
    ) -> Option<DiffRow> {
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
        // The server reads the new text, not what it replaced.
        let (problems, hints, notes, link) = match side {
            DocumentSide::New => (
                problems(document.diagnostics(), start, &text, colors, window),
                hints(document, self.viewport, start, &text, &base, colors),
                self.notes,
                (self.link).and_then(|link| local_range(&text, start, link)),
            ),
            DocumentSide::Base => (Vec::new(), Vec::new(), None, None),
        };
        let underlines = Underlines {
            problems: &problems,
            link: link.as_ref(),
            ..Underlines::default()
        };
        let styles = runs(&text, base, &colored, &words, underlines);
        // The page is laid out by its text alone, before it has the hints.
        let without_hints = (!hints.is_empty())
            .then(|| DisplayLine::compose(start, text.clone(), styles.clone(), &[]).into());
        let element = LineElement {
            display: DisplayLine::compose(start, text, styles, &hints).into(),
            as_tall_as: without_hints,
            fills: Vec::new(),
            scroll_x: Pixels::ZERO,
            wrap: self.wrap.map(|wrap| wrap.indent),
            interaction: notes.map(|(row, painted)| painted.note(row)),
        };
        let marks = self.wrap.is_some_and(|wrap| wrap.marks);
        Some(DiffRow::new(kind, number, element).marks(marks))
    }
}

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

/// Asks for the syntax and the language server's colors of the rows `shown`, and for the rows
/// `around` too when any of those are missing.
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
    let analysis = text_covering(read, shown)
        .filter(|shown| read.language_server_needed(viewport, shown))
        .and_then(|_| text_covering(read, around));
    if wanted.is_empty() && analysis.is_none() {
        return;
    }
    let stamp = read.lines_stamp();
    let viewport = viewport.clone();
    let document = document.clone();
    cx.defer(move |cx| {
        document.update(cx, |document, cx| {
            // The next frame asks again.
            if document.lines_stamp() != stamp {
                return;
            }
            for (side, ranges) in wanted {
                document
                    .request_viewport_syntax(&viewport, side, ranges, cx)
                    .ok();
            }
            if let Some(range) = analysis {
                document.request_viewport_analysis(&viewport, range, cx);
            }
        });
    });
}
