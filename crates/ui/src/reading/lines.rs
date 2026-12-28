//! Every changed file as one run of rows, and the changes among them that a step goes to.

use std::{collections::HashMap, ops::Range};

use gpui::SharedString;
use model::DiffLine;

use crate::editor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PageRow {
    /// The file it's in, by its place in the list.
    pub file: usize,
    pub kind: RowKind,
    /// Whether it's a changed line, or stands in for them.
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    Header,
    Code(editor::Row),
    /// Stands in for the code of a file with none to show.
    Note(NoLines),
    /// The comment with this id.
    Comment(usize),
    /// Where a comment is being written.
    Writing,
}

pub(super) struct Under {
    pub file: usize,
    /// `None` for what goes right under the file's header.
    pub line: Option<DiffLine>,
    pub kind: RowKind,
}

/// `None` for a row that can't be commented on.
pub(super) fn diff_line(row: &editor::Row) -> Option<DiffLine> {
    match row {
        editor::Row::Line { line, .. } => Some(DiffLine::New(*line)),
        editor::Row::Removed { line, .. } => Some(DiffLine::Old(*line)),
        _ => None,
    }
}

fn is_changed(row: &editor::Row) -> bool {
    matches!(
        row,
        editor::Row::Removed { .. } | editor::Row::Line { added: true, .. }
    )
}

impl RowKind {
    /// Whether it's something put under a line, which doesn't come between it and the next.
    pub fn is_under_line(&self) -> bool {
        matches!(self, Self::Comment(_) | Self::Writing)
    }
}

impl PageRow {
    pub fn line(&self) -> Option<DiffLine> {
        match &self.kind {
            RowKind::Code(row) => diff_line(row),
            _ => None,
        }
    }
}

/// A run of changed lines with nothing unchanged between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub file: usize,
    pub rows: Range<usize>,
}

/// What a file shows under its header.
#[derive(Clone, Debug)]
pub(super) enum Body {
    Code(Vec<editor::Row>),
    Note(NoLines),
}

impl Body {
    pub fn no_lines(&self) -> Option<NoLines> {
        match self {
            Self::Code(_) => None,
            Self::Note(why) => Some(*why),
        }
    }
}

/// Why a file has no lines to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoLines {
    Binary,
    Moved,
    Empty,
    /// Something else about it changed, such as whether it can be run.
    Same,
    /// Its versions couldn't be read.
    Failed,
    /// This many conflicts come before its changes, or none when a side deleted the file.
    Conflicts(usize),
}

impl NoLines {
    /// True when it has lines to read once something is done about it.
    pub fn blocks(self) -> bool {
        matches!(self, Self::Failed | Self::Conflicts(_))
    }

    /// For its place on the page.
    pub fn sentence(self) -> SharedString {
        match self {
            Self::Binary => "Binary file".into(),
            Self::Moved => "Moved, with no lines changed".into(),
            Self::Empty => "Empty file".into(),
            Self::Same => "No lines changed".into(),
            Self::Failed => "Couldn't read it".into(),
            Self::Conflicts(0) => "A conflict to resolve first".into(),
            Self::Conflicts(1) => "1 conflict to resolve first".into(),
            Self::Conflicts(count) => format!("{count} conflicts to resolve first").into(),
        }
    }

    /// For the file list, where the line counts would be.
    pub fn word(self) -> &'static str {
        match self {
            Self::Binary => "Binary",
            Self::Moved => "Moved",
            Self::Empty => "Empty",
            Self::Same => "No lines",
            Self::Failed => "Not read",
            Self::Conflicts(_) => "Conflicts",
        }
    }
}

#[derive(Default)]
pub(super) struct Lines {
    pub rows: Vec<PageRow>,
    pub changes: Vec<Change>,
    files: Vec<FileLines>,
}

struct FileLines {
    header: usize,
    changes: Range<usize>,
}

impl Lines {
    /// Puts what goes `under` their lines in order too.
    pub fn new<'a>(
        bodies: impl IntoIterator<Item = &'a Body>,
        under: impl IntoIterator<Item = Under>,
    ) -> Self {
        let mut below: HashMap<_, Vec<_>> = HashMap::new();
        for Under { file, line, kind } in under {
            below.entry((file, line)).or_default().push(kind);
        }
        let mut lines = Self::default();
        for (file, body) in bodies.into_iter().enumerate() {
            let header = lines.rows.len();
            let first_change = lines.changes.len();
            lines.rows.push(PageRow {
                file,
                kind: RowKind::Header,
                changed: false,
            });
            lines.put_under(file, below.remove(&(file, None)));
            match body {
                Body::Note(note) => lines.push(file, RowKind::Note(*note), true),
                Body::Code(rows) => {
                    for row in rows {
                        lines.push(file, RowKind::Code(row.clone()), is_changed(row));
                        if let Some(line) = diff_line(row) {
                            lines.put_under(file, below.remove(&(file, Some(line))));
                        }
                    }
                }
            }
            lines.files.push(FileLines {
                header,
                changes: first_change..lines.changes.len(),
            });
        }
        lines
    }

    fn put_under(&mut self, file: usize, below: Option<Vec<RowKind>>) {
        let below = below.into_iter().flatten().map(|kind| PageRow {
            file,
            kind,
            changed: false,
        });
        self.rows.extend(below);
    }

    fn push(&mut self, file: usize, kind: RowKind, changed: bool) {
        let row = self.rows.len();
        let mut before = self.rows.iter().rev();
        let before = before.find(|row| !row.kind.is_under_line());
        let follows = before.is_some_and(|row| row.changed);
        self.rows.push(PageRow {
            file,
            kind,
            changed,
        });
        if !changed {
            return;
        }
        match self.changes.last_mut().filter(|_| follows) {
            Some(change) => change.rows.end = row + 1,
            None => self.changes.push(Change {
                file,
                rows: row..row + 1,
            }),
        }
    }

    pub fn header(&self, file: usize) -> usize {
        self.files[file].header
    }

    /// The comments on the whole file, and one being written on it.
    pub fn under_header(&self, file: usize) -> Range<usize> {
        let start = self.header(file) + 1;
        let rows = self.rows[start..].iter();
        let count = rows.take_while(|row| row.kind.is_under_line()).count();
        start..start + count
    }

    /// Counts its header too.
    pub fn rows_of(&self, file: usize) -> Range<usize> {
        let end = match self.files.get(file + 1) {
            Some(next) => next.header,
            None => self.rows.len(),
        };
        self.header(file)..end
    }

    /// `None` when a fold hides the line.
    pub fn row_of(&self, file: usize, line: DiffLine) -> Option<usize> {
        self.rows_of(file)
            .find(|&row| self.rows[row].line() == Some(line))
    }

    /// Counts among every file's changes.
    pub fn changes_in(&self, file: usize) -> Range<usize> {
        self.files[file].changes.clone()
    }
}

#[cfg(test)]
mod tests;
