//! A `ReviewBackend` for the `reviews` folder in the state folder, with a folder for each worktree
//! and a file in it for each source of changes.

use std::{
    fs, io,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::Result;
use disk::replace_file;
use model::{
    DiffLine, ReviewBackend, SavedComment, SavedFile, SavedPlace, SavedReview, Source, Texts,
    sha256,
};
use serde::{Deserialize, Serialize};

use crate::state_folder;

#[derive(Debug)]
pub struct ReviewsFolder {
    dir: PathBuf,
}

impl ReviewsFolder {
    /// In Tarkka's state folder. `None` when there's no home folder.
    pub fn find() -> Option<Self> {
        Some(Self::new(state_folder()?.join("reviews")))
    }

    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Named after the worktree's folder, and its whole path in a hash, as others can share the
    /// name.
    fn file(&self, worktree: &Path, source: &Source) -> PathBuf {
        let name = worktree.file_name().unwrap_or_default().to_string_lossy();
        let hash = sha256([&*worktree.to_string_lossy()]);
        let source = match source {
            Source::Uncommitted => "uncommitted",
            Source::Commit(sha) => sha,
        };
        (self.dir)
            .join(format!("{name}-{}", &hash[..16]))
            .join(format!("{source}.toml"))
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    /// Seconds since 1970.
    written: u64,
    #[serde(default, rename = "comment")]
    comments: Vec<Comment>,
    #[serde(default, rename = "file")]
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Comment {
    path: PathBuf,
    text: String,
    included: bool,
    /// The lines it's on, or none once they changed.
    lines: Option<Vec<Line>>,
    diff: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    New(usize),
    Old(usize),
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    id: String,
    changed: usize,
    /// The first line of each run of read ones, and the one after its last.
    read: Vec<(usize, usize)>,
    old: Option<String>,
    new: Option<String>,
}

impl File {
    fn new(review: &SavedReview, now: SystemTime) -> Self {
        let comments = review.comments.iter().map(|comment| {
            let (lines, diff) = match &comment.place {
                SavedPlace::Lines { lines, diff } => (Some(lines), diff),
                SavedPlace::Outdated(diff) => (None, diff),
            };
            let line = |line: &DiffLine| match *line {
                DiffLine::New(line) => Line::New(line),
                DiffLine::Old(line) => Line::Old(line),
            };
            Comment {
                path: comment.path.clone(),
                text: comment.text.clone(),
                included: comment.included,
                lines: lines.map(|lines| lines.iter().map(line).collect()),
                diff: diff.clone(),
            }
        });
        let files = review.files.iter().map(|file| Entry {
            path: file.path.clone(),
            id: file.id.clone(),
            changed: file.changed,
            read: file.read.iter().map(|it| (it.start, it.end)).collect(),
            old: file.texts.as_ref().map(|texts| texts.old.to_string()),
            new: file.texts.as_ref().map(|texts| texts.new.to_string()),
        });
        let since = now.duration_since(SystemTime::UNIX_EPOCH);
        Self {
            written: since.unwrap_or_default().as_secs(),
            comments: comments.collect(),
            files: files.collect(),
        }
    }

    /// The review in the file at `path`, if there's a file.
    fn read(path: &Path) -> Result<Option<Self>> {
        match fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            text => Ok(Some(toml::from_str(&text?)?)),
        }
    }

    fn review(self) -> SavedReview {
        let comments = self.comments.into_iter().map(|comment| {
            let line = |line| match line {
                Line::New(line) => DiffLine::New(line),
                Line::Old(line) => DiffLine::Old(line),
            };
            SavedComment {
                path: comment.path,
                place: match comment.lines {
                    Some(lines) => SavedPlace::Lines {
                        lines: lines.into_iter().map(line).collect(),
                        diff: comment.diff,
                    },
                    None => SavedPlace::Outdated(comment.diff),
                },
                text: comment.text,
                included: comment.included,
            }
        });
        let files = self.files.into_iter().map(|file| SavedFile {
            path: file.path,
            id: file.id,
            changed: file.changed,
            read: (file.read.into_iter())
                .map(|(start, end)| Range { start, end })
                .collect(),
            texts: file.old.zip(file.new).map(|(old, new)| Texts {
                old: old.as_str().into(),
                new: new.as_str().into(),
            }),
        });
        SavedReview {
            comments: comments.collect(),
            files: files.collect(),
        }
    }
}

impl ReviewBackend for ReviewsFolder {
    fn read(&self, worktree: &Path, source: &Source) -> Result<Option<SavedReview>> {
        Ok(File::read(&self.file(worktree, source))?.map(File::review))
    }

    fn write(
        &self,
        worktree: &Path,
        source: &Source,
        review: &SavedReview,
        now: SystemTime,
    ) -> Result<()> {
        let path = self.file(worktree, source);
        if !review.is_empty() {
            return replace_file(&path, &toml::to_string(&File::new(review, now))?);
        }
        match fs::remove_file(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => Ok(removed?),
        }
    }

    /// Leaves files it can't read, which a newer Tarkka may have written, and passes over what it
    /// can't list or remove.
    fn forget_read(&self, then: SystemTime) -> Result<()> {
        let folders = match fs::read_dir(&self.dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            folders => folders?,
        };
        for folder in folders.flatten().map(|folder| folder.path()) {
            let files = fs::read_dir(&folder).into_iter().flatten().flatten();
            for path in files.map(|file| file.path()) {
                let Ok(Some(file)) = File::read(&path) else {
                    continue;
                };
                let written = SystemTime::UNIX_EPOCH + Duration::from_secs(file.written);
                if written < then && file.comments.is_empty() {
                    fs::remove_file(&path).ok();
                }
            }
            // Only one with nothing left in it goes.
            fs::remove_dir(&folder).ok();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
