//! Edits to the whole lines a selection touches: indenting, outdenting and commenting them.

use std::ops::{Range, RangeInclusive};

use gpui::{Context, Window};
use model::{Comment, Rope};

use super::{
    Editor,
    keys::{Indent, Outdent, ToggleComment},
    saving::AUTO_SAVE_DELAY,
};
use crate::text_editing::{Selection, movement};

/// What Tab inserts, unless the line is indented with tabs.
const INDENT: &str = "    ";

/// The bytes to replace, in the text before any edit, and what replaces them.
type Edit = (Range<usize>, &'static str);

/// The lines `selection` touches. One that ends at a line's start leaves that line out.
fn touched(text: &Rope, selection: &Range<usize>) -> RangeInclusive<usize> {
    let first = text.byte_to_line(selection.start);
    let last = text.byte_to_line(selection.end);
    let ends_at_start = last > first && selection.end == text.line_to_byte(last);
    first..=last - usize::from(ends_at_start)
}

/// One level of indentation for `lines`: a tab when any of them starts with one.
fn indentation(text: &Rope, mut lines: RangeInclusive<usize>) -> &'static str {
    if lines.any(|line| movement::line(text, line).1.starts_with('\t')) {
        "\t"
    } else {
        INDENT
    }
}

/// The edits that indent each of `lines` that has text by one level.
fn indents(text: &Rope, lines: RangeInclusive<usize>) -> Vec<Edit> {
    let indent = indentation(text, lines.clone());
    lines
        .filter_map(|line| {
            let (start, line) = movement::line(text, line);
            (!line.is_empty()).then_some((start..start, indent))
        })
        .collect()
}

/// The edits that take one level of indentation off each of `lines`: a tab, or as many spaces as
/// one level has.
fn outdents(text: &Rope, lines: RangeInclusive<usize>) -> Vec<Edit> {
    lines
        .filter_map(|line| {
            let (start, line) = movement::line(text, line);
            let width = if line.starts_with('\t') {
                1
            } else {
                let spaces = line.bytes().take(INDENT.len());
                spaces.take_while(|byte| *byte == b' ').count()
            };
            (width > 0).then_some((start..start + width, ""))
        })
        .collect()
}

/// A line's text, the byte it starts at, and how many spaces and tabs it starts with. Other
/// whitespace, such as a no-break space, counts as text, so any offset inside the indentation is
/// between characters.
struct Line {
    start: usize,
    indent: usize,
    text: String,
}

impl Line {
    fn new(text: &Rope, index: usize) -> Self {
        let (start, text) = movement::line(text, index);
        Self {
            start,
            indent: text.len() - text.trim_start_matches([' ', '\t']).len(),
            text,
        }
    }

    fn is_blank(&self) -> bool {
        self.indent == self.text.len()
    }

    /// Where its text starts, after the indentation.
    fn text_start(&self) -> usize {
        self.start + self.indent
    }

    /// Where its text ends, before any trailing spaces.
    fn text_end(&self) -> usize {
        self.start + self.text.trim_end().len()
    }
}

/// The edits that comment `lines` out, or uncomment them when they're comments already. Blank
/// lines are left alone, unless every line is blank.
fn comment_toggles(text: &Rope, lines: RangeInclusive<usize>, comment: Comment) -> Vec<Edit> {
    let mut lines: Vec<Line> = lines.map(|line| Line::new(text, line)).collect();
    if lines.iter().any(|line| !line.is_blank()) {
        lines.retain(|line| !line.is_blank());
    }
    match comment {
        Comment::Line(marker) => line_comment_toggles(&lines, marker),
        Comment::Block(open, close) => block_comment_toggles(&lines, open, close),
    }
}

/// Uncomments `lines` when each starts with `marker`, taking one space after it along. Otherwise
/// puts `marker` and a space on each, lined up at the shallowest indentation.
fn line_comment_toggles(lines: &[Line], marker: &'static str) -> Vec<Edit> {
    let commented = |line: &Line| line.text[line.indent..].starts_with(marker);
    if lines.iter().all(commented) {
        let uncomment = |line: &Line| {
            let after = line.text_start() + marker.len();
            let space = line.text[line.indent + marker.len()..].starts_with(' ');
            (line.text_start()..after + usize::from(space), "")
        };
        return lines.iter().map(uncomment).collect();
    }
    let column = lines.iter().map(|line| line.indent).min().unwrap_or(0);
    let comment = |line: &Line| {
        let at = line.start + column;
        [(at..at, marker), (at..at, " ")]
    };
    lines.iter().flat_map(comment).collect()
}

/// Wraps `lines` in one comment, from the first line's text to the last line's, or takes that
/// comment's markers off when it's there, with the space inside each.
fn block_comment_toggles(lines: &[Line], open: &'static str, close: &'static str) -> Vec<Edit> {
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return Vec::new();
    };
    let (start, end) = (first.text_start(), last.text_end());
    let opened = first.text[first.indent..].starts_with(open);
    let closed = last.text.trim_end().ends_with(close);
    if !(opened && closed && end - start >= open.len() + close.len()) {
        return vec![
            (start..start, open),
            (start..start, " "),
            (end..end, " "),
            (end..end, close),
        ];
    }
    let inside = start + open.len()..end - close.len();
    let space_after = first.text[inside.start - first.start..].starts_with(' ');
    let opening = start..inside.start + usize::from(space_after);
    let space_before =
        inside.end > opening.end && last.text[..inside.end - last.start].ends_with(' ');
    vec![
        (opening, ""),
        (inside.end - usize::from(space_before)..end, ""),
    ]
}

/// Where `offset` is once `edits` apply. Text put in right at `offset` lands before it when
/// `pushed`, and after it otherwise.
fn follow(offset: usize, edits: &[Edit], pushed: bool) -> usize {
    let mut moved = offset;
    for (range, text) in edits {
        if range.end < offset || (range.end == offset && (pushed || !range.is_empty())) {
            moved = moved + text.len() - range.len();
        } else if range.start < offset {
            // Inside replaced text, it goes to the replacement's end.
            return moved - (offset - range.start) + text.len();
        } else {
            break;
        }
    }
    moved
}

impl Editor {
    /// Indents the selected lines when the selection spans more than one, and types one level of
    /// indentation otherwise.
    pub(super) fn indent(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let lines = touched(text, &self.selection.range);
        if lines.start() == lines.end() {
            self.insert(None, indentation(text, lines), cx);
        } else {
            self.edit_lines(indents(text, lines), cx);
        }
    }

    pub(super) fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let edits = outdents(text, touched(text, &self.selection.range));
        self.edit_lines(edits, cx);
    }

    /// Comments the selected lines out, or uncomments them, the way the file's language writes
    /// a comment. Does nothing in a language without one.
    pub(super) fn toggle_comment(
        &mut self,
        _: &ToggleComment,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = &self.document else {
            return;
        };
        let document = document.read(cx);
        let Some(comment) = document.comment() else {
            return;
        };
        let text = document.text();
        let edits = comment_toggles(text, touched(text, &self.selection.range), comment);
        self.edit_lines(edits, cx);
    }

    /// Applies `edits` as one undo step, and keeps the selection on the text it was on. Does
    /// nothing in a read-only document, or where one would change a conflict's line that doesn't
    /// show.
    fn edit_lines(&mut self, edits: Vec<Edit>, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let text = document.read(cx).text();
        let reaches = |(range, _): &Edit| {
            let line = text.byte_to_line(range.start);
            self.conflicts.blank_on(line).is_some() || self.hides(line, cx)
        };
        if edits.is_empty() || !self.editable(cx) || edits.iter().any(reaches) {
            return;
        }
        self.clear_hover(cx);
        let auto_saves = self.auto_saves(cx);
        document.update(cx, |document, cx| {
            document.edit_all(&edits, cx);
            if auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
        });
        let range = &self.selection.range;
        // A selection grows over text put in at its start. A cursor moves past it.
        let start = follow(range.start, &edits, range.is_empty());
        self.selection = Selection {
            range: start..follow(range.end, &edits, true),
            reversed: self.selection.reversed,
            marked: None,
        };
        self.goal = None;
        self.reveal_cursor(cx);
    }
}

#[cfg(test)]
mod tests;
