//! Schedules syntax, and the language server's hints and colors, from the laid-out list and maps
//! model spans to rendered lines.

use std::ops::Range;

use gpui::{App, Entity, Hsla, WeakEntity};
use model::{ConflictSide, Document, DocumentSide, SyntaxViewport, TokenRole, TokenSpan};
use theme::SyntaxColors;

use super::{Editor, Row, display_line::local_range};
use crate::text_editing::movement::line_bytes;

// Keep nearby rows colored while scrolling a few lines at a time.
const PREFETCH_ROWS: usize = 8;

/// The rows each of the three panes shows, from the left: ours, the result, theirs. They're the
/// same unless the panes close over an empty result, and without the panes.
pub(super) type PaneRows = [Range<usize>; 3];

/// Where the editor's own text is among [`PaneRows`].
const RESULT: usize = 1;

/// What to ask one document for, for the rows in view.
pub(super) struct SyntaxRequest {
    pub(super) document: Entity<Document>,
    pub(super) viewport: SyntaxViewport,
    pub(super) syntax: Vec<(DocumentSide, Vec<Range<usize>>)>,
    pub(super) analysis: Option<Range<usize>>,
}

impl SyntaxRequest {
    fn asks(&self) -> bool {
        !self.syntax.is_empty() || self.analysis.is_some()
    }

    fn send(self, cx: &mut App) {
        self.document.update(cx, |document, cx| {
            for (side, ranges) in self.syntax {
                document
                    .request_viewport_syntax(&self.viewport, side, ranges, cx)
                    .expect("viewport ranges come from the current document");
            }
            if let Some(range) = self.analysis {
                document.request_viewport_analysis(&self.viewport, range, cx);
            }
        });
    }
}

impl Editor {
    /// Called in prepaint, after the list has resolved its actual scroll anchor
    /// and measured the viewport. Submit from a deferred app update.
    pub(super) fn schedule_syntax(editor: &WeakEntity<Self>, cx: &mut App) {
        let Some(view) = editor.upgrade() else { return };
        if view.read(cx).syntax_wanted(cx).is_empty() {
            return;
        }
        let editor = editor.clone();
        cx.defer(move |cx| {
            let Some(view) = editor.upgrade() else { return };
            // Read the latest rows and source again in case a document update
            // was queued during the frame.
            let wanted = view.read(cx).syntax_wanted(cx);
            for request in wanted {
                request.send(cx);
            }
        });
    }

    /// What the editor's document and those of a conflict's sides should be asked for.
    fn syntax_wanted(&self, cx: &App) -> Vec<SyntaxRequest> {
        let own = self.document.clone().map(|document| SyntaxRequest {
            document,
            viewport: self.syntax_viewport.clone(),
            syntax: self.syntax_requests(cx),
            analysis: self.language_server_request(cx),
        });
        let in_view = self.rows_in_view();
        let lines = |file, rows: &PaneRows| self.conflict_lines_of(file, rows);
        own.into_iter()
            .chain(self.panes.syntax_requests(lines, in_view, cx))
            .filter(SyntaxRequest::asks)
            .collect()
    }

    /// The lines of `file`, a side's or what both sides started from, that `rows` show.
    fn conflict_lines_of(&self, file: ConflictSide, rows: &PaneRows) -> Vec<usize> {
        let [ours, result, theirs] = rows.clone();
        let inline = self.rows[result].iter().filter_map(|row| match row {
            Row::Sided { line, side, .. } => line.of(file, *side),
            _ => None,
        });
        inline
            .chain(self.panes.lines_beside(file, [ours, theirs]))
            .collect()
    }

    /// The rows in view, and those with [`PREFETCH_ROWS`] more each way. None when no row is in
    /// view.
    fn rows_in_view(&self) -> Option<[PaneRows; 2]> {
        let count = self.rows.len();
        let visible = self
            .visible_rows()
            .map(|rows| rows.start.min(count)..rows.end.min(count));
        let around = visible.clone().map(|rows| {
            rows.start.saturating_sub(PREFETCH_ROWS)..(rows.end + PREFETCH_ROWS).min(count)
        });
        (!visible[RESULT].is_empty()).then_some([visible, around])
    }

    /// The rows in the viewport.
    fn visible_rows(&self) -> PaneRows {
        if self.panes.closes {
            return self.panes.closed.rows();
        }
        let start = self.list.logical_scroll_top().item_ix.min(self.rows.len());
        let bottom = self.list.viewport_bounds().bottom();
        let end = (start..self.rows.len())
            .take_while(|&index| {
                self.list
                    .bounds_for_item(index)
                    .is_some_and(|bounds| bounds.top() < bottom)
            })
            .last()
            .map_or(start, |index| index + 1);
        std::array::from_fn(|_| start..end)
    }

    /// The bytes to ask the language server's hints and colors for, when the visible text's are
    /// missing or out of date: from the first visible line to the last, with a few more each side.
    fn language_server_request(&self, cx: &App) -> Option<Range<usize>> {
        let document = self.document.as_ref()?.read(cx);
        let [visible, around] = self.rows_in_view()?.map(|rows| rows[RESULT].clone());
        let covering = |rows: Range<usize>| {
            let ranges = source_ranges(document, DocumentSide::New, &self.rows[rows]);
            Some(ranges.first()?.start..ranges.last()?.end)
        };
        let shown = covering(visible)?;
        if !document.language_server_needed(&self.syntax_viewport, &shown) {
            return None;
        }
        covering(around)
    }

    fn syntax_requests(&self, cx: &App) -> Vec<(DocumentSide, Vec<Range<usize>>)> {
        let (Some(document), Some(in_view)) = (&self.document, self.rows_in_view()) else {
            return Vec::new();
        };
        let [visible, around] = in_view.map(|rows| rows[RESULT].clone());
        let document = document.read(cx);
        [DocumentSide::Base, DocumentSide::New]
            .into_iter()
            .filter_map(|side| {
                let ranges = |rows: Range<usize>| source_ranges(document, side, &self.rows[rows]);
                let shown = ranges(visible.clone());
                if !document.syntax_viewport_needs(&self.syntax_viewport, side, &shown) {
                    return None;
                }
                let wanted = if shown.is_empty() {
                    shown
                } else {
                    ranges(around.clone())
                };
                Some((side, wanted))
            })
            .collect()
    }
}

/// The bytes of `side` that `rows` show, in order.
pub(super) fn source_ranges(
    document: &Document,
    side: DocumentSide,
    rows: &[Row],
) -> Vec<Range<usize>> {
    let text = document.side_text(side);
    let lines = rows.iter().filter_map(|row| match (side, row) {
        (DocumentSide::Base, Row::Removed { line, .. }) => Some(*line),
        (DocumentSide::New, row) => row.text_line(),
        _ => None,
    });
    coalesced(lines.filter_map(|line| line_bytes(text, line)).collect())
}

/// `ranges` in order, without the empty ones, and with those that touch or overlap joined.
pub(super) fn coalesced(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|range| !range.is_empty());
    ranges.sort_by_key(|range| range.start);
    ranges.dedup_by(|next, last| {
        let joins = next.start <= last.end;
        if joins {
            last.end = last.end.max(next.end);
        }
        joins
    });
    ranges
}

pub(super) fn foregrounds(
    spans: &[TokenSpan],
    start: usize,
    text: &str,
    syntax: &SyntaxColors,
) -> Vec<(Range<usize>, Hsla)> {
    let first = spans.partition_point(|span| span.bytes().end <= start);
    spans[first..]
        .iter()
        .take_while(|span| span.bytes().start < start + text.len())
        .filter_map(|span| {
            Some((
                local_range(text, start, &span.bytes())?,
                match span.role() {
                    TokenRole::Keyword => syntax.keyword,
                    TokenRole::String => syntax.string,
                    TokenRole::Number => syntax.number,
                    TokenRole::Comment => syntax.comment,
                    TokenRole::Type => syntax.r#type,
                    TokenRole::AbstractClass => syntax.abstract_class,
                    TokenRole::Interface => syntax.interface,
                    TokenRole::Enum => syntax.r#enum,
                    TokenRole::TypeParameter => syntax.type_parameter,
                    TokenRole::Function => syntax.function,
                    TokenRole::Method => syntax.method,
                    TokenRole::StaticMethod => syntax.static_method,
                    TokenRole::AbstractMethod => syntax.abstract_method,
                    TokenRole::FunctionCall => syntax.call,
                    TokenRole::MethodCall => syntax.method_call,
                    TokenRole::Variable => syntax.variable,
                    TokenRole::Parameter => syntax.parameter,
                    TokenRole::CapturedVariable => syntax.captured_variable,
                    TokenRole::Property => syntax.property,
                    TokenRole::Constant => syntax.constant,
                    TokenRole::Annotation => syntax.annotation,
                    TokenRole::Operator => syntax.operator,
                    TokenRole::Tag => syntax.tag,
                    TokenRole::TagAttribute => syntax.tag_attribute,
                    TokenRole::TagValue => syntax.tag_value,
                    TokenRole::Plain => return None,
                },
            ))
        })
        .collect()
}
