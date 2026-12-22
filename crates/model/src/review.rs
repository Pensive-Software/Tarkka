//! What people said about lines of a set of changes, as a forge keeps it.

use std::path::PathBuf;

/// A line of a file's diff, by its place in the text it's in, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffLine {
    /// In the new text, changed or not.
    New(usize),
    /// Removed, so only in the old text.
    Old(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewComment {
    pub author: String,
    pub text: String,
}

/// Where a thread is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewPlace {
    /// On the lines from `first` through `last`, in the order the diff has them.
    Lines { first: DiffLine, last: DiffLine },
    /// On code that has changed since, as the diff was then, each line after its `+`, `-` or
    /// space.
    Outdated(String),
}

/// A comment on some lines, and the replies to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewThread {
    pub path: PathBuf,
    pub place: ReviewPlace,
    pub comments: Vec<ReviewComment>,
    pub resolved: bool,
}
