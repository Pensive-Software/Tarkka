//! Which commit each line of a fake worktree's files is from, worked out from the versions its
//! commits keep.

use std::time::Duration;

use super::{FakeWorktree, Recorded, worktree::old_path};
use crate::{Blame, Blamed, FileChange, LineCommit, LineDiff, Version, fixtures::as_of};

const HOUR: u64 = 60 * 60;
/// Who wrote the commits, newest first, starting over after the last.
const AUTHORS: &[(&str, &str)] = &[
    ("Sam Doe", "sam@example.com"),
    ("Ines Vale", "ines@example.com"),
    ("Theo Park", "theo@example.com"),
    ("Noor Hale", "noor@example.com"),
    ("Ada Moss", "ada@example.com"),
];
/// How many days ago, newest first. Those after the last are a year older each time.
const DAYS_AGO: &[u64] = &[0, 1, 2, 4, 9, 22, 60, 130, 290];

impl FakeWorktree {
    /// `None` when the commit or the file isn't here. `sample` is its text when no commit keeps it.
    /// Lines that no commit of the branch added are spread over the base's, a few lines each.
    pub fn blame(&self, file: &Blamed, sample: Option<&Version>) -> Option<Blame> {
        let has = |commits: &&[Recorded; 2]| commits.iter().any(|it| it.commit.sha == file.commit);
        if let Some(commits) = self.pull_requests.iter().find(has) {
            let checked_out = FakeWorktree {
                commits: commits.to_vec(),
                earlier: self.commits.iter().chain(&self.earlier).cloned().collect(),
                ..FakeWorktree::default()
            };
            return checked_out.blame(file, None);
        }
        let at = (self.commits.iter()).position(|it| it.commit.sha == file.commit)?;
        let mut text = as_text(sample.or_else(|| self.committed(at, file))?)?;
        let mut path = file.path.as_path();
        // Where each line is in `text`, until its commit is found.
        let mut left: Vec<_> = (0..text.lines().count()).map(Some).collect();
        let mut from = vec![None; left.len()];
        let since = |it: &&Recorded| Some(it.commit.sha.as_ref()) != file.since.as_deref();
        for (nth, recorded) in (at..).zip(self.commits[at..].iter().take_while(since)) {
            let Some((changed, old, new)) = recorded.files().find(|(it, ..)| it.path == path)
            else {
                continue;
            };
            let (old, new) = (as_text(old).unwrap_or_default(), as_text(new)?);
            // The samples' versions are excerpts, so one commit's may not be the next one's.
            let to_new = LineDiff::new(text, new);
            let to_old = LineDiff::new(new, old);
            for (line, from) in left.iter_mut().zip(&mut from) {
                let Some(Ok(in_new)) = line.map(|line| to_new.follow(line)) else {
                    continue;
                };
                *line = to_old.follow(in_new).ok();
                if line.is_none() {
                    *from = Some(nth);
                }
            }
            (path, text) = (old_path(changed), old);
        }
        let earlier = self.earlier.iter().filter(|it| !it.commit.merge);
        let earlier: Vec<_> = earlier.collect();
        let oldest = self.commits.len() - 1;
        if file.since.is_none() {
            for (index, from) in from.iter_mut().enumerate() {
                let spread = |count: usize| self.commits.len() + index / 3 * 2 % count;
                let count = Some(earlier.len()).filter(|&count| count > 0);
                from.get_or_insert_with(|| count.map_or(oldest, spread));
            }
        }
        let commits = (self.commits.iter().chain(earlier))
            .enumerate()
            .map(line_commit)
            .collect();
        Some(Blame::new(commits, from))
    }

    /// `file` in its commit, the one at `index` from the newest.
    fn committed(&self, index: usize, file: &Blamed) -> Option<&Version> {
        let path = file.path.as_path();
        let (newer, older) = self.commits.split_at(index);
        let made = older.iter().flat_map(Recorded::files);
        let made = made
            .filter(|(file, ..)| file.path == path)
            .map(|it| it.2)
            .next();
        let changed = || {
            let mut files = newer.iter().rev().flat_map(Recorded::files);
            Some(files.find(|(file, ..)| old_path(file) == path)?.1)
        };
        // The samples' HEAD can have another excerpt than the newest commit, and only what a commit
        // changed is asked for since another.
        match (index, &file.since) {
            (0, None) => self.head.get(path),
            _ => made.or_else(changed).or_else(|| self.head.get(path)),
        }
    }
}

impl Recorded {
    /// Each file it changes, with its old and new version.
    fn files(&self) -> impl Iterator<Item = (&FileChange, &Version, &Version)> {
        let files = self.files.iter().zip(&self.versions);
        files.map(|(file, (old, new))| (file, old, new))
    }
}

fn as_text(version: &Version) -> Option<&str> {
    match version {
        Version::Text(text) => Some(text),
        Version::Missing | Version::Binary(_) => None,
    }
}

fn line_commit((index, Recorded { commit, .. }): (usize, &Recorded)) -> LineCommit {
    let (author, email) = AUTHORS[index % AUTHORS.len()];
    let past = (index + 1).saturating_sub(DAYS_AGO.len()) as u64;
    let days = DAYS_AGO[index.min(DAYS_AGO.len() - 1)] + past * 365;
    LineCommit {
        sha: commit.sha.clone(),
        title: commit.title.clone(),
        author: author.into(),
        email: email.into(),
        written: as_of() - Duration::from_secs((days * 24 + 2) * HOUR),
    }
}
