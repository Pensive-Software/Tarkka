//! What's saved of a review between openings: the comments that weren't sent and the lines read,
//! and the backend that saves it.

use std::{
    fmt::Debug,
    ops::Range,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::Result;

use crate::{DiffLine, Rope, Source, sha256};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedReview {
    pub comments: Vec<SavedComment>,
    pub files: Vec<SavedFile>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedComment {
    pub path: PathBuf,
    pub place: SavedPlace,
    pub text: String,
    /// Whether it goes in what's sent or copied.
    pub included: bool,
}

/// Where a comment is, with its code as the diff has it, each line after its `+`, `-` or space.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedPlace {
    /// On these lines of the [`SavedFile`] with its path.
    Lines { lines: Vec<DiffLine>, diff: String },
    /// On code that has changed since.
    Outdated(String),
}

/// A file as it was when its review was saved.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedFile {
    pub path: PathBuf,
    /// The [`Texts::id`] of its texts then.
    pub id: String,
    /// How many of its lines were changed.
    pub changed: usize,
    /// Which of those were read, by their place among them.
    pub read: Vec<Range<usize>>,
    /// Its texts, saved when it has a comment on its lines, to find those again after it changed.
    pub texts: Option<Texts>,
}

/// Both texts of a changed file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Texts {
    pub old: Rope,
    pub new: Rope,
}

impl Texts {
    /// A line without its line ending.
    pub fn line(&self, line: DiffLine) -> String {
        let line = match line {
            DiffLine::Old(line) => self.old.get_line(line),
            DiffLine::New(line) => self.new.get_line(line),
        };
        let line = line.map(|line| line.to_string()).unwrap_or_default();
        line.trim_end_matches(['\r', '\n']).to_string()
    }

    /// Names these texts, the same between runs.
    pub fn id(&self) -> String {
        // Where one ends, so moving text from one to the other makes other texts.
        let old_ends = format!("{}:", self.old.len_bytes());
        let texts = self.old.chunks().chain(self.new.chunks());
        sha256(std::iter::once(old_ends.as_str()).chain(texts))
    }
}

impl SavedReview {
    /// Whether there's nothing in it to save.
    pub fn is_empty(&self) -> bool {
        self.comments.is_empty() && self.files.iter().all(|file| file.read.is_empty())
    }

    /// Takes the comments of `saved` that aren't among the `known` ones, which this review has or
    /// had. Another window with the same changes open saved those.
    pub(crate) fn take_others(&mut self, saved: Self, known: &[SavedComment]) {
        let is_other = |comment: &SavedComment| !known.contains(comment);
        for mut comment in saved.comments.into_iter().filter(is_other) {
            if self.comments.contains(&comment) {
                continue;
            }
            if let SavedPlace::Lines { diff, .. } = &comment.place {
                let of = |file: &&SavedFile| file.path == comment.path;
                let then = saved.files.iter().find(of);
                let now = self.files.iter_mut().find(|file| file.path == comment.path);
                match (then, now) {
                    (Some(then), Some(now)) if then.id == now.id => {
                        now.texts = now.texts.take().or_else(|| then.texts.clone());
                    }
                    (Some(then), None) => self.files.push(then.clone()),
                    _ => comment.place = SavedPlace::Outdated(diff.clone()),
                }
            }
            self.comments.push(comment);
        }
    }
}

/// Saves one review for each source of changes in each worktree.
pub trait ReviewBackend: Send + Sync + Debug {
    /// The review last written, or `None` when there's none.
    fn read(&self, worktree: &Path, source: &Source) -> Result<Option<SavedReview>>;
    /// Replaces the review with `review`, written at `now`, or forgets it when that's empty.
    fn write(
        &self,
        worktree: &Path,
        source: &Source,
        review: &SavedReview,
        now: SystemTime,
    ) -> Result<()>;
    /// Forgets each review last written before `then`, unless it has comments.
    fn forget_read(&self, then: SystemTime) -> Result<()>;
}

#[cfg(test)]
mod tests;
