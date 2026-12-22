//! Draws the lines of a conflict that are only there to read, with the words that differ from
//! what both sides started from filled.

use std::ops::Range;

use components::LineKind;
use gpui::{App, Hsla, Window};
use model::{ConflictSide, DocumentSide, TokenSpan, changed_words};
use theme::ActiveTheme;

use super::{
    Editor,
    display_line::{DisplayLine, Underlines, runs},
    line::LineElement,
    side_lines::SideLine,
    syntax::foregrounds,
};
use crate::text_editing::movement;

/// A line's text, from the byte it starts at of what `spans` color.
struct Source<'a> {
    spans: &'a [TokenSpan],
    start: usize,
    text: String,
}

/// How a line of a conflict is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// With its changed words filled.
    Marked,
    /// As it goes into the result.
    Plain,
    /// Faint, for a side that was dismissed.
    Dismissed,
}

impl Editor {
    /// What `side` of a conflict shows on `line`.
    pub(super) fn conflict_line(
        &self,
        line: SideLine,
        side: ConflictSide,
        look: Look,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let words = (look == Look::Marked).then(|| self.changed_in(line, cx));
        let source = match line {
            SideLine::Own { line, in_file, .. } => {
                let merged = self.merged_source(line, cx)?;
                self.in_side_file(side, in_file, &merged.text, cx)
                    .unwrap_or(merged)
            }
            SideLine::Removed { line, .. } => {
                let (spans, start, text) = self.panes.base_line(line, cx)?;
                Source { spans, start, text }
            }
        };
        let words = words.flatten().unwrap_or_default();
        Some(self.read_only(source, &words, look == Look::Dismissed, window, cx))
    }

    /// The words of `line` that differ from the line it pairs with, and the fill behind them.
    pub(super) fn changed_in(&self, line: SideLine, cx: &App) -> Option<Vec<(Range<usize>, Hsla)>> {
        let (kind, base, merged) = match line {
            SideLine::Own { line, pair, .. } => (LineKind::Added, pair?, line),
            SideLine::Removed { line, pair } => (LineKind::Removed, line, pair?),
        };
        let (.., base) = self.panes.base_line(base, cx)?;
        let (removed, added) = changed_words(&base, &self.merged_source(merged, cx)?.text);
        let words = match line {
            SideLine::Own { .. } => added,
            SideLine::Removed { .. } => removed,
        };
        let fill = kind.word_fill(&cx.theme().colors)?;
        Some(words.into_iter().map(|range| (range, fill)).collect())
    }

    /// The colors of a line of a conflict reading `text`, which is line `in_file` of `side`'s
    /// file. The markers around it in the merged text keep that from being parsed as code. None
    /// when the line was edited since, so it's no longer the side's.
    pub(super) fn side_foregrounds(
        &self,
        side: ConflictSide,
        in_file: Option<usize>,
        text: &str,
        cx: &App,
    ) -> Option<Vec<(Range<usize>, Hsla)>> {
        let source = self.in_side_file(side, in_file, text, cx)?;
        let syntax = &cx.theme().colors.syntax;
        Some(foregrounds(source.spans, source.start, text, syntax))
    }

    fn in_side_file<'a>(
        &self,
        side: ConflictSide,
        in_file: Option<usize>,
        text: &str,
        cx: &'a App,
    ) -> Option<Source<'a>> {
        let (spans, start, own) = self.panes.side_line(side, in_file?, cx)?;
        (own == text).then_some(Source {
            spans,
            start,
            text: own,
        })
    }

    /// Line `line` of `side`'s file, from the panes' sides.
    pub(super) fn side_line(
        &self,
        side: ConflictSide,
        line: usize,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let (spans, start, text) = self.panes.side_line(side, line, cx)?;
        Some(self.read_only(Source { spans, start, text }, &[], false, window, cx))
    }

    fn merged_source<'a>(&self, line: usize, cx: &'a App) -> Option<Source<'a>> {
        let document = self.document.as_ref()?.read(cx);
        let (start, text) = movement::line(document.text(), line);
        Some(Source {
            spans: document.syntax_spans(&self.syntax_viewport, DocumentSide::New),
            start,
            text,
        })
    }

    fn read_only(
        &self,
        Source { spans, start, text }: Source,
        words: &[(Range<usize>, Hsla)],
        dimmed: bool,
        window: &Window,
        cx: &App,
    ) -> LineElement {
        let colors = &cx.theme().colors;
        let mut base = window.text_style().to_run(text.len());
        let foregrounds = if dimmed {
            base.color = colors.text_disabled;
            Vec::new()
        } else {
            foregrounds(spans, start, &text, &colors.syntax)
        };
        let underlines = Underlines {
            problems: &[],
            marked: None,
            link: None,
        };
        let styles = runs(&text, base, &foregrounds, words, underlines);
        LineElement {
            display: DisplayLine::compose(start, text, styles, &[]).into(),
            fills: Vec::new(),
            scroll_x: self.scroll_x,
            wrap: self.wrap_indent(),
            interaction: None,
        }
    }
}
