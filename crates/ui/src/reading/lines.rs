//! Every changed file as one run of rows, header then code, and the changes among them that a
//! step goes to.

use std::ops::Range;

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
}

impl NoLines {
    /// For its place on the page.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Binary => "Binary file",
            Self::Moved => "Moved, with no lines changed",
            Self::Empty => "Empty file",
            Self::Same => "No lines changed",
        }
    }

    /// For the file list, where the line counts would be.
    pub fn word(self) -> &'static str {
        match self {
            Self::Binary => "Binary",
            Self::Moved => "Moved",
            Self::Empty => "Empty",
            Self::Same => "No lines",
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
    /// The rows of files with these `bodies`, in order.
    pub fn new<'a>(bodies: impl IntoIterator<Item = &'a Body>) -> Self {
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
        let follows = self.rows.last().is_some_and(|row| row.changed.is_some());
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
