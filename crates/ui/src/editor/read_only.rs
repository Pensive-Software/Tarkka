//! Draws the lines of a conflict that are only there to read, with the words that differ from
//! what both sides started from filled.

use std::ops::Range;

use components::LineKind;
use gpui::{App, Hsla, Window};
use model::{DocumentSide, TokenSpan, changed_words};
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

impl Editor {
    /// What a side of a conflict shows on `line`, faint and unmarked when it was `dismissed`.
    pub(super) fn conflict_line(
        &self,
        line: SideLine,
        dismissed: bool,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let words = self.changed_in(line, cx).filter(|_| !dismissed);
        let source = match line {
            SideLine::Own { line, .. } => self.merged_source(line, cx)?,
            SideLine::Removed { line, .. } => {
                let (spans, start, text) = self.panes.base_line(line, cx)?;
                Source { spans, start, text }
            }
        };
        let words = words.unwrap_or_default();
        Some(self.read_only(source, &words, dismissed, window, cx))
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

    /// Line `line` of the merged text.
    pub(super) fn merged_line(
        &self,
        line: usize,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let source = self.merged_source(line, cx)?;
        Some(self.read_only(source, &[], false, window, cx))
    }

    /// Line `line` of `side`'s file, from the panes' sides.
    pub(super) fn side_line(
        &self,
        side: model::ConflictSide,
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
