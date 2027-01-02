//! Draws the lines of a conflict that are only there to read, with the words that differ from
//! what both sides started from filled.

use std::ops::Range;

use components::LineKind;
use gpui::{App, Hsla, Window};
use model::{ConflictSide, Rope, TokenSpan, changed_words};
use theme::ActiveTheme;

use super::{
    Editor,
    display_line::{DisplayLine, Underlines, runs},
    line::LineElement,
    side_lines::SideLine,
    syntax::foregrounds,
};
use crate::text_editing::movement;

struct Source<'a> {
    spans: &'a [TokenSpan],
    start: usize,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// With its changed words filled.
    Marked,
    /// As it goes into the result.
    Plain,
    /// Faint, for a side that was dismissed.
    Dismissed,
}

impl Look {
    pub(super) fn of(dismissed: bool) -> Self {
        if dismissed {
            Look::Dismissed
        } else {
            Look::Marked
        }
    }
}

impl Editor {
    /// `line` counts the lines of `text`.
    pub(super) fn conflict_line(
        &self,
        text: &Rope,
        line: SideLine,
        side: ConflictSide,
        look: Look,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let words = (look == Look::Marked).then(|| self.changed_in(text, line, cx));
        let source = match line {
            SideLine::Own { line, in_file, .. } => {
                let (start, text) = movement::line(text, line);
                // One edited since is no line of the side's file, whose colors it would have.
                let edited = Source {
                    spans: &[],
                    start,
                    text,
                };
                self.in_side_file(side, in_file, &edited.text, cx)
                    .unwrap_or(edited)
            }
            SideLine::Removed { line, .. } => {
                let (spans, start, text) = self.panes.file_line(ConflictSide::Base, line, cx)?;
                Source { spans, start, text }
            }
        };
        let words = words.flatten().unwrap_or_default();
        Some(self.read_only(source, &words, look == Look::Dismissed, window, cx))
    }

    /// Returns the changed words, each with the fill behind it.
    pub(super) fn changed_in(
        &self,
        text: &Rope,
        line: SideLine,
        cx: &App,
    ) -> Option<Vec<(Range<usize>, Hsla)>> {
        let (kind, base, own) = match line {
            SideLine::Own { line, pair, .. } => (LineKind::Added, pair?, line),
            SideLine::Removed { line, pair } => (LineKind::Removed, line, pair?),
        };
        let (.., base) = self.panes.file_line(ConflictSide::Base, base, cx)?;
        let (removed, added) = changed_words(&base, &movement::line(text, own).1);
        let words = match line {
            SideLine::Own { .. } => added,
            SideLine::Removed { .. } => removed,
        };
        let fill = kind.word_fill(&cx.theme().colors)?;
        Some(words.into_iter().map(|range| (range, fill)).collect())
    }

    /// The markers around the line in the merged text keep it from being parsed as code, so its
    /// colors come from line `in_file` of `side`'s file. `None` when the line was edited since, so
    /// it's no longer the side's.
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
        let (spans, start, own) = self.panes.file_line(side, in_file?, cx)?;
        (own == text).then_some(Source {
            spans,
            start,
            text: own,
        })
    }

    pub(super) fn side_line(
        &self,
        side: ConflictSide,
        line: usize,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let (spans, start, text) = self.panes.file_line(side, line, cx)?;
        Some(self.read_only(Source { spans, start, text }, &[], false, window, cx))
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
            as_tall_as: None,
            display: DisplayLine::compose(start, text, styles, &[]).into(),
            fills: Vec::new(),
            scroll_x: self.scroll_x,
            wrap: self.wrap_indent(),
            interaction: None,
        }
    }
}
