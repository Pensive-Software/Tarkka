//! A repository's open pull requests, as a forge lists them for one person.

use std::{collections::HashSet, path::PathBuf, time::SystemTime};

use gpui::SharedString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: usize,
    pub title: SharedString,
    pub author: SharedString,
    pub draft: bool,
    /// The branch it merges into.
    pub base: SharedString,
    pub added: usize,
    pub removed: usize,
    pub files: usize,
    /// The folders its files are in, by the name people know them by.
    pub folders: Vec<SharedString>,
    pub labels: Vec<Label>,
    pub updated: SystemTime,
    /// When its newest commit was pushed.
    pub pushed: SystemTime,
    pub checks: Checks,
    /// Whether it conflicts with its base.
    pub conflicts: bool,
    /// Each reviewer's latest review, newest first.
    pub reviews: Vec<Review>,
}

/// A label, in the color the repository gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name: SharedString,
    pub color: [u8; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: usize,
    pub failed: usize,
    pub running: usize,
}

impl Checks {
    pub fn total(self) -> usize {
        self.passed + self.failed + self.running
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub by: SharedString,
    pub verdict: Verdict,
    pub at: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Approved,
    ChangesRequested,
    Commented,
    /// A review that stopped counting, such as an approval from before newer commits.
    Dismissed,
}

impl PullRequest {
    /// Where its reviews leave it: changes one person requested outweigh another's approval.
    /// `None` until someone reviews it.
    pub fn verdict(&self) -> Option<Verdict> {
        let said = |verdict| self.reviews.iter().any(|review| review.verdict == verdict);
        [Verdict::ChangesRequested, Verdict::Approved]
            .into_iter()
            .find(|&verdict| said(verdict))
            .or(self.reviews.first().map(|review| review.verdict))
    }

    /// Whether commits were pushed after its newest review.
    pub fn pushed_since_review(&self) -> bool {
        (self.reviews.first()).is_some_and(|newest| self.pushed > newest.at)
    }

    /// Lines added and removed.
    pub fn lines(&self) -> usize {
        self.added + self.removed
    }
}

/// The open pull requests, and what the person looking has to do with them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequests {
    /// The name they go by on the forge.
    pub me: SharedString,
    /// The one updated last comes first.
    pub open: Vec<PullRequest>,
    /// The numbers of the ones waiting for their review.
    pub wanted: Vec<usize>,
    /// The ones that change a file their branch changes too, with that file. The one with the most
    /// in common comes first.
    pub nearby: Vec<(usize, PathBuf)>,
    /// The numbers of the ones with commits pushed since they last read them.
    pub unread: HashSet<usize>,
    /// The numbers of the ones that build on each other, from the one that merges first.
    pub stacks: Vec<Vec<usize>>,
}

impl PullRequests {
    pub fn get(&self, number: usize) -> Option<&PullRequest> {
        self.open.iter().find(|pull| pull.number == number)
    }

    /// The stack `number` is in, from the one that merges first.
    pub fn stack(&self, number: usize) -> Option<&[usize]> {
        (self.stacks.iter())
            .find(|stack| stack.contains(&number))
            .map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests;
