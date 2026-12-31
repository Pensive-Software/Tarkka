//! Every commit of a branch, read apart from its changes, since there can be hundreds of thousands.

use std::collections::{HashMap, HashSet};

use gpui::SharedString;

use crate::{Changes, Commit};

/// The commits up to the one that was checked out when they were read, newest first.
#[derive(Debug)]
pub struct History {
    commits: Vec<Commit>,
    /// Where each one is in `commits`, by its SHA.
    places: HashMap<SharedString, usize>,
}

impl History {
    pub fn new(commits: Vec<Commit>) -> Self {
        let places = commits.iter().enumerate();
        let places = places.map(|(at, commit)| (commit.sha.clone(), at));
        Self {
            places: places.collect(),
            commits,
        }
    }

    pub fn commits(&self) -> &[Commit] {
        &self.commits
    }

    pub fn commit(&self, sha: &str) -> Option<&Commit> {
        Some(&self.commits[*self.places.get(sha)?])
    }

    /// The commits that `changes` doesn't list. When the branch has moved since these were read,
    /// they start past the last one it lists, since a newer one may be gone.
    pub fn unlisted(&self, changes: &Changes) -> impl Iterator<Item = &Commit> {
        let current = self.commits.first().map(|commit| &commit.sha) == changes.head.as_ref();
        let listed = || changes.commits.iter().chain(&changes.earlier);
        let last = listed().last().and_then(|last| self.places.get(&last.sha));
        let from = match (current, last) {
            (true, _) => 0,
            (false, Some(last)) => last + 1,
            (false, None) => self.commits.len(),
        };
        let listed: HashSet<_> = listed().map(|commit| commit.sha.clone()).collect();
        let rest = self.commits[from..].iter();
        rest.filter(move |commit| !listed.contains(&commit.sha))
    }
}

#[cfg(test)]
mod tests;
