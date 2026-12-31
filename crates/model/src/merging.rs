//! Whether a pull request can merge, what's in its way, and how it merges.

use std::time::SystemTime;

use gpui::SharedString;

use crate::{PullRequestState, PullRequestSummary};

/// Whether an open pull request can merge, with every open one under it in its stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mergeable {
    Ready,
    /// The forge hasn't said, such as while it works out whether it conflicts. It lets the person try.
    Unknown,
    Blocked(Block),
}

/// What has to change before a pull request can merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// The one with this number, which merges before it.
    Under(usize, UnderBlock),
    Conflicts,
    /// It isn't on top of the newest commit of the one under it.
    OutOfStep,
    /// How many checks that have to pass haven't.
    Checks(usize),
    ChangesRequested,
    NeedsApproval,
    /// Its base has commits it has to have first.
    Behind,
    /// A rule of its base that the forge doesn't name.
    Rule,
    /// Its base allows none of the ways its repository has.
    NoWay,
    /// Its stack is so long that the forge doesn't say what's under it.
    LongStack,
}

/// What keeps one lower in the stack from merging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnderBlock {
    Closed,
    Draft,
    Conflicts,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMethod {
    /// Its commits go on the base, with one that says they came from it.
    MergeCommit,
    /// They become one commit.
    Squash,
    /// They're made again on top of the base.
    Rebase,
}

/// A way to merge a pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merge {
    pub method: MergeMethod,
    /// The message of the commit it makes. Both parts are empty for [`MergeMethod::Rebase`], which makes
    /// none of its own. Otherwise the forge writes a part that's empty.
    pub title: String,
    /// Its lines end in `\n`.
    pub body: String,
}

/// What merges and where to, as the person was told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergePlan {
    pub number: usize,
    /// The newest commit they saw of it.
    pub commit: String,
    /// The branch it all ends up on.
    pub target: SharedString,
    /// The numbers of those under it that merge with it, the first to merge first.
    pub under: Vec<usize>,
    /// Whether it goes through a merge queue.
    pub queue: bool,
}

/// Who merged a pull request, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedBy {
    pub name: SharedString,
    pub at: SystemTime,
}

/// Those in `stack` that merge before `number`, without the ones that did.
pub fn merging_before(
    stack: &[PullRequestSummary],
    number: usize,
) -> impl Iterator<Item = &PullRequestSummary> {
    let at = stack.iter().position(|pull| pull.number == number);
    let under = &stack[..at.unwrap_or(0)];
    under
        .iter()
        .filter(|pull| pull.state != PullRequestState::Merged)
}

impl UnderBlock {
    /// `None` when `pull` is up for review.
    pub fn of(pull: &PullRequestSummary) -> Option<Self> {
        match pull.state {
            PullRequestState::Closed => Some(Self::Closed),
            PullRequestState::Open if pull.draft => Some(Self::Draft),
            PullRequestState::Open | PullRequestState::Merged => None,
        }
    }
}
