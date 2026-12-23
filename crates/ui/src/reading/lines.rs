//! Every changed file as one run of rows, header then code, and the changes among them that a
//! step goes to.

use std::{collections::HashMap, ops::Range};

use gpui::SharedString;
use model::DiffLine;

use crate::editor;

/// One row of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PageRow {
    /// The file it's in, by its place in the list.
    pub file: usize,
    pub kind: RowKind,
    /// Which of the page's changed lines it is, counted across every file.
    pub changed: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    Header,
    Code(editor::Row),
    /// Stands in for the code of a file with none to show. Reading it reads the file.
    Note(NoLines),
    /// The comment with this id.
    Comment(usize),
    /// Where a comment is being written.
    Writing,
}

/// A row that goes under a line of `file`.
pub(super) struct Under {
    pub file: usize,
    pub line: DiffLine,
    pub kind: RowKind,
}

/// The line `row` shows, if it's one to comment on.
pub(super) fn diff_line(row: &editor::Row) -> Option<DiffLine> {
    match row {
        editor::Row::Line { line, .. } => Some(DiffLine::New(*line)),
        editor::Row::Removed { line, .. } => Some(DiffLine::Old(*line)),
        _ => None,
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
    /// Whether it has lines to read once something is done about it.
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
    changed: Range<usize>,
}

impl Lines {
    /// The rows of files with these `bodies`, with what goes `under` their lines, in order.
    pub fn new<'a>(
        bodies: impl IntoIterator<Item = &'a Body>,
        under: impl IntoIterator<Item = Under>,
    ) -> Self {
        let mut below: HashMap<_, Vec<_>> = HashMap::new();
        for Under { file, line, kind } in under {
            below.entry((file, line)).or_default().push(kind);
        }
        let mut lines = Self::default();
        let mut changed = 0;
        for (file, body) in bodies.into_iter().enumerate() {
            let header = lines.rows.len();
            let (first_change, first_changed) = (lines.changes.len(), changed);
            lines.rows.push(PageRow {
                file,
                kind: RowKind::Header,
                changed: None,
            });
            match body {
                Body::Note(note) => lines.push(file, RowKind::Note(*note), true, &mut changed),
                Body::Code(rows) => {
                    for row in rows {
                        let counts = matches!(
                            row,
                            editor::Row::Removed { .. } | editor::Row::Line { added: true, .. }
                        );
                        lines.push(file, RowKind::Code(row.clone()), counts, &mut changed);
                        let below = diff_line(row).and_then(|line| below.remove(&(file, line)));
                        lines
                            .rows
                            .extend(below.into_iter().flatten().map(|kind| PageRow {
                                file,
                                kind,
                                changed: None,
                            }));
                    }
                }
            }
            lines.files.push(FileLines {
                header,
                changes: first_change..lines.changes.len(),
                changed: first_changed..changed,
            });
        }
        lines
    }

    fn push(&mut self, file: usize, kind: RowKind, counts: bool, changed: &mut usize) {
        let row = self.rows.len();
        // What's under a line doesn't come between it and the next.
        let before = self
            .rows
            .iter()
            .rev()
            .find(|row| !matches!(row.kind, RowKind::Comment(_) | RowKind::Writing));
        let follows = before.is_some_and(|row| row.changed.is_some());
        self.rows.push(PageRow {
            file,
            kind,
            changed: counts.then_some(*changed),
        });
        if !counts {
            return;
        }
        *changed += 1;
        match self.changes.last_mut().filter(|_| follows) {
            Some(change) => change.rows.end = row + 1,
            None => self.changes.push(Change {
                file,
                rows: row..row + 1,
            }),
        }
    }

    /// The row of `file`'s header.
    pub fn header(&self, file: usize) -> usize {
        self.files[file].header
    }

    /// `file`'s rows, its header among them.
    pub fn rows_of(&self, file: usize) -> Range<usize> {
        let end = match self.files.get(file + 1) {
            Some(next) => next.header,
            None => self.rows.len(),
        };
        self.header(file)..end
    }

    /// The row that shows `line` of `file`, unless a fold hides it.
    pub fn row_of(&self, file: usize, line: DiffLine) -> Option<usize> {
        self.rows_of(file)
            .find(|&row| self.rows[row].line() == Some(line))
    }

    /// `file`'s changes, among all of them.
    pub fn changes_in(&self, file: usize) -> Range<usize> {
        self.files[file].changes.clone()
    }

    /// `file`'s changed lines, among all of them.
    pub fn changed_in(&self, file: usize) -> Range<usize> {
        self.files[file].changed.clone()
    }

    /// How many changed lines there are.
    pub fn changed(&self) -> usize {
        self.files.last().map_or(0, |file| file.changed.end)
    }
}

#[cfg(test)]
mod tests;
