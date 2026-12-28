//! Comments and reviews that weren't sent, and keeping the comments until the app quits while no
//! page shows them.

use std::path::PathBuf;

use super::Projects;
use crate::{DiffLine, ForgeId, ForgeRepository, PendingId, ReviewThread, Rope, Source};

/// What a page of comments is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CommentsOn {
    PullRequest {
        repository: ForgeRepository,
        number: usize,
    },
    /// Uncommitted changes or a commit.
    Changes { worktree: PathBuf, source: Source },
}

/// What was written on one page that wasn't sent.
#[derive(Clone, Debug)]
pub struct UnsentPage {
    pub on: CommentsOn,
    /// The pull request's or the commit's. Empty for uncommitted changes.
    pub title: String,
    pub summary: Option<UnsentSummary>,
    pub comments: Vec<UnsentComment>,
}

/// What's written of a review apart from its comments.
#[derive(Clone, Debug)]
pub struct UnsentSummary {
    /// Never blank.
    pub text: String,
    /// Whether it's on its way, or was sent without an answer.
    pub may_be_sent: bool,
}

#[derive(Clone, Debug)]
pub struct UnsentComment {
    pub thread: ReviewThread,
    /// The thread on the forge that this is a reply to. `None` for a comment that isn't a reply.
    pub answers: Option<ForgeId>,
    /// `None` for one that's on old code already.
    pub code: Option<CommentedCode>,
    /// Whether it goes in what's sent or copied.
    pub included: bool,
    /// The comment in its pull request's review that this was going to change, for one that was
    /// still being written.
    pub changes: Option<PendingId>,
}

/// The lines a comment is on and the file they're in, to find them again once it has changed.
#[derive(Clone, Debug)]
pub struct CommentedCode {
    pub lines: Vec<DiffLine>,
    /// How they read as a diff, for once they're gone.
    pub diff: String,
    pub old: Rope,
    pub new: Rope,
}

impl Projects {
    /// Adds to the ones that are kept already, which another window can have left.
    pub fn keep_unsent(&mut self, page: UnsentPage) {
        match self.unsent.iter_mut().find(|kept| kept.on == page.on) {
            Some(kept) => kept.comments.extend(page.comments),
            None => self.unsent.push(page),
        }
    }

    /// The pages that aren't open, in the order they closed.
    pub fn kept_unsent(&self) -> &[UnsentPage] {
        &self.unsent
    }

    /// They're the caller's to keep from then on, so two windows never hold the same one.
    pub fn take_unsent(&mut self, on: &CommentsOn) -> Vec<UnsentComment> {
        let page = self.unsent.iter().position(|kept| kept.on == *on);
        page.map_or_else(Vec::new, |page| self.unsent.remove(page).comments)
    }
}
