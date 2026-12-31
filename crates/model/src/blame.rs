//! Which commit each line of a committed file is from.

use std::{path::PathBuf, time::SystemTime};

use gpui::SharedString;

/// A file as a commit has it, to say where its lines are from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blamed {
    /// In full.
    pub commit: String,
    pub path: PathBuf,
    /// Looks no further back than this commit, so finding only what came after it is quick.
    pub since: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blame {
    commits: Vec<LineCommit>,
    /// Each line's commit in `commits`.
    lines: Vec<Option<usize>>,
}

/// The commit a line is from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineCommit {
    /// In full.
    pub sha: SharedString,
    pub title: SharedString,
    pub author: SharedString,
    pub email: SharedString,
    /// When it was written, which a rebase or an amend keeps.
    pub written: SystemTime,
}

impl LineCommit {
    /// Who wrote it on GitHub, when they used the address GitHub gives out to keep their own
    /// private.
    pub fn login(&self) -> Option<&str> {
        let name = self.email.strip_suffix("@users.noreply.github.com")?;
        Some(name.split_once('+').map_or(name, |(_, login)| login))
    }
}

impl Blame {
    /// `lines` has each line's place in `commits`.
    pub fn new(commits: Vec<LineCommit>, lines: Vec<Option<usize>>) -> Self {
        Self { commits, lines }
    }

    /// The commit the line at `index` is from. `None` when [`Blamed::since`] leaves it out.
    pub fn line(&self, index: usize) -> Option<&LineCommit> {
        self.commits.get((*self.lines.get(index)?)?)
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
}
