//! The code a comment is on, with a little of what's above it: for showing beside the comment
//! and for telling an agent where to look.

use std::ops::RangeInclusive;

use model::{DiffLine, Document};

use super::lines::{Lines, RowKind};
use crate::editor;

/// How many lines above the comment's show too.
const ABOVE: usize = 2;
/// Past this many lines, the middle ones are left out where it's only shown.
const LONGEST: usize = 6;
const FIRST: usize = 3;
const LAST: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SnippetRow {
    /// Above the lines the comment is on.
    Above(editor::Row),
    Line(editor::Row),
    /// Stands for this many lines.
    Cut(usize),
}

/// The code in `rows` and what's above it, down to the nearest fold.
pub(super) fn snippet(lines: &Lines, rows: RangeInclusive<usize>) -> Vec<SnippetRow> {
    let code = |row: usize| match &lines.rows[row].kind {
        RowKind::Code(code) => Some(code.clone()),
        _ => None,
    };
    let mut above: Vec<_> = (0..*rows.start())
        .rev()
        .filter(|&row| !matches!(lines.rows[row].kind, RowKind::Comment(_) | RowKind::Writing))
        .map_while(|row| code(row).filter(|row| super::lines::diff_line(row).is_some()))
        .take(ABOVE)
        .map(SnippetRow::Above)
        .collect();
    above.reverse();
    above.extend(rows.filter_map(code).map(SnippetRow::Line));
    above
}

/// `snippet` with the middle of a long run of lines left out.
pub(super) fn shortened(mut snippet: Vec<SnippetRow>) -> Vec<SnippetRow> {
    let above = snippet
        .iter()
        .take_while(|row| matches!(row, SnippetRow::Above(_)))
        .count();
    let count = snippet.len() - above;
    if count > LONGEST {
        let cut = above + FIRST..snippet.len() - LAST;
        let left_out = SnippetRow::Cut(cut.len());
        snippet.splice(cut, [left_out]);
    }
    snippet
}

/// `snippet` as a diff writes it, each line after its `+`, `-` or space.
pub(super) fn diff_text(snippet: &[SnippetRow], document: &Document) -> String {
    let lines = snippet.iter().filter_map(|row| match row {
        SnippetRow::Above(row) | SnippetRow::Line(row) => {
            let (mark, text) = match row {
                editor::Row::Line { line, added, .. } => {
                    let mark = if *added { '+' } else { ' ' };
                    (mark, document.text().line(*line).to_string())
                }
                editor::Row::Removed { line, .. } => ('-', document.base_line(*line).to_string()),
                _ => return None,
            };
            Some(format!("{mark}{}", text.trim_end_matches(['\r', '\n'])))
        }
        SnippetRow::Cut(_) => None,
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// What the lines in `rows` are called, such as "53-55", or nothing when all of them are removed.
pub(super) fn numbers(lines: &Lines, rows: RangeInclusive<usize>) -> Option<String> {
    let mut numbers = rows.filter_map(|row| match lines.rows[row].line()? {
        DiffLine::New(line) => Some(line + 1),
        DiffLine::Old(_) => None,
    });
    let first = numbers.next()?;
    Some(match numbers.next_back() {
        Some(last) => format!("{first}-{last}"),
        None => first.to_string(),
    })
}
