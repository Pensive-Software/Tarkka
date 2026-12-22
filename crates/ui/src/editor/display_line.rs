//! Composes one displayed row and maps between its display bytes and document bytes.

use std::{iter::Peekable, ops::Range};

use gpui::{Hsla, SharedString, TextRun, UnderlineStyle};
use theme::HAIRLINE;

/// Inline text occupies space on screen at a single document offset.
pub(super) struct InlineText {
    pub anchor: usize,
    pub text: SharedString,
    pub style: TextRun,
}

enum Origin {
    SourceText(Range<usize>),
    AnchoredText(usize),
}

struct LinePart {
    origin: Origin,
    display_start: usize,
    style: TextRun,
}

impl LinePart {
    fn source(&self) -> Range<usize> {
        match &self.origin {
            Origin::SourceText(bytes) => bytes.clone(),
            Origin::AnchoredText(anchor) => *anchor..*anchor,
        }
    }
}

pub(super) struct DisplayLine {
    pub text: SharedString,
    parts: Vec<LinePart>,
    source: Range<usize>,
}

impl DisplayLine {
    /// Runs cover the source in order. Inserts use ordered absolute UTF-8
    /// boundaries on this line and are displayed in input order at a shared anchor.
    pub fn compose(start: usize, text: String, runs: Vec<TextRun>, inserts: &[InlineText]) -> Self {
        let source = start..start + text.len();
        let mut parts = Vec::with_capacity(runs.len() + inserts.len());
        let mut displayed = (!inserts.is_empty()).then(String::new);
        let mut display_offset = 0;
        let mut push = |origin, slice: &str, mut style: TextRun| {
            if slice.is_empty() {
                return;
            }
            style.len = slice.len();
            parts.push(LinePart {
                origin,
                display_start: display_offset,
                style,
            });
            if let Some(buffer) = &mut displayed {
                buffer.push_str(slice);
            }
            display_offset += slice.len();
        };

        let mut inserts = inserts.iter().peekable();
        let mut offset = 0;
        for run in runs {
            let end = offset + run.len;
            while let Some(insert) = inserts.next_if(|insert| insert.anchor < start + end) {
                let at = insert
                    .anchor
                    .checked_sub(start)
                    .expect("anchor precedes line");
                push(
                    Origin::SourceText(start + offset..insert.anchor),
                    &text[offset..at],
                    run.clone(),
                );
                push(
                    Origin::AnchoredText(insert.anchor),
                    &insert.text,
                    insert.style.clone(),
                );
                offset = at;
            }
            push(
                Origin::SourceText(start + offset..start + end),
                &text[offset..end],
                run,
            );
            offset = end;
        }
        assert_eq!(offset, text.len(), "styles must cover the source line");
        for insert in inserts {
            assert_eq!(insert.anchor, source.end, "anchor beyond line");
            push(
                Origin::AnchoredText(insert.anchor),
                &insert.text,
                insert.style.clone(),
            );
        }
        Self {
            text: displayed.unwrap_or(text).into(),
            parts,
            source,
        }
    }

    pub fn runs(&self) -> Vec<TextRun> {
        self.parts.iter().map(|part| part.style.clone()).collect()
    }

    /// The document offset of the source text at `display`, or `None` inside anchored text.
    pub fn source_at(&self, display: usize) -> Option<usize> {
        let index = self
            .parts
            .partition_point(|part| part.display_start + part.style.len <= display);
        let part = self.parts.get(index)?;
        match part.origin {
            Origin::SourceText(ref bytes) => Some(bytes.start + display - part.display_start),
            Origin::AnchoredText(_) => None,
        }
    }

    pub fn source_offset(&self, display: usize) -> usize {
        let index = self
            .parts
            .partition_point(|part| part.display_start + part.style.len <= display);
        self.parts.get(index).map_or(self.source.end, |part| {
            let bytes = part.source();
            bytes.start + (display - part.display_start).min(bytes.len())
        })
    }

    /// At an insert's anchor the caret sits before the inserted text.
    pub fn display_offset(&self, source: usize) -> usize {
        let source = source.clamp(self.source.start, self.source.end);
        let index = self
            .parts
            .partition_point(|part| part.source().end < source);
        self.parts.get(index).map_or(self.text.len(), |part| {
            part.display_start + source.saturating_sub(part.source().start)
        })
    }
}

/// Clip absolute bytes to the displayed line, preserving scalar boundaries.
pub(crate) fn local_range(text: &str, start: usize, bytes: &Range<usize>) -> Option<Range<usize>> {
    let from = bytes.start.max(start) - start;
    let to = bytes.end.min(start + text.len()).saturating_sub(start);
    (from < to && text.is_char_boundary(from) && text.is_char_boundary(to)).then_some(from..to)
}

/// What's underlined in a line's text, each ordered and disjoint.
#[derive(Clone, Copy, Default)]
pub(super) struct Underlines<'a> {
    /// The problems a server reports.
    pub problems: &'a [(Range<usize>, UnderlineStyle)],
    /// The input method's unfinished text.
    pub marked: Option<&'a Range<usize>>,
    /// The word a Ctrl click goes to the definition of.
    pub link: Option<&'a Range<usize>>,
}

/// Merge ordered, disjoint ranges within each layer. Every run uses the same
/// font, even where foreground, background and underlines overlap. Where
/// underlines overlap, the IME's replaces the link's, which replaces a problem's.
/// A link is underlined in its text's color.
pub(super) fn runs(
    text: &str,
    base: TextRun,
    foregrounds: &[(Range<usize>, Hsla)],
    highlights: &[(Range<usize>, Hsla)],
    underlines: Underlines,
) -> Vec<TextRun> {
    let mut problems = underlines.problems.iter().cloned().peekable();
    let mut foregrounds = foregrounds.iter().cloned().peekable();
    let mut highlights = highlights.iter().cloned().peekable();
    let one = |range: Option<&Range<usize>>| {
        range
            .cloned()
            .map(|range| (range, ()))
            .into_iter()
            .peekable()
    };
    let mut marked = one(underlines.marked);
    let mut link = one(underlines.link);
    let straight = |color| UnderlineStyle {
        color: Some(color),
        thickness: HAIRLINE,
        wavy: false,
    };
    let mut offset = 0;
    let mut result = Vec::new();
    while offset < text.len() {
        let mut end = text.len();
        let color = layer(&mut foregrounds, text, offset, &mut end).unwrap_or(base.color);
        let background = layer(&mut highlights, text, offset, &mut end);
        let problem = layer(&mut problems, text, offset, &mut end);
        let linked = layer(&mut link, text, offset, &mut end).map(|()| straight(color));
        let underline = layer(&mut marked, text, offset, &mut end)
            .map(|()| straight(base.color))
            .or(linked)
            .or(problem);
        result.push(TextRun {
            len: end - offset,
            color,
            background_color: background,
            underline,
            ..base.clone()
        });
        offset = end;
    }
    result
}

fn layer<T: Copy>(
    ranges: &mut Peekable<impl Iterator<Item = (Range<usize>, T)>>,
    text: &str,
    offset: usize,
    end: &mut usize,
) -> Option<T> {
    while let Some((range, value)) = ranges.peek() {
        if range.end <= offset
            || range.is_empty()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            ranges.next();
        } else if range.start > offset {
            *end = (*end).min(range.start);
            return None;
        } else {
            *end = (*end).min(range.end);
            return Some(*value);
        }
    }
    None
}

#[cfg(test)]
mod tests;
