//! The queue that merges pull requests into a branch one after another, and a pull request's place in
//! it.

use std::time::Duration;

/// The queue a pull request goes through to merge.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeQueue {
    /// About how long one that's added now takes to merge. `None` when the forge doesn't say.
    pub wait: Option<Duration>,
    /// `None` when it isn't in the queue.
    pub place: Option<QueuePlace>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueuePlace {
    /// Counted from 1. `None` until the forge says.
    pub position: Option<usize>,
    /// Whether its checks run with those ahead of it merged in.
    pub checking: bool,
    /// About how long until it merges. `None` when the forge doesn't say.
    pub left: Option<Duration>,
    /// Whether the person looking added it.
    pub mine: bool,
}
