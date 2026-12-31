//! The queue that merges pull requests into a branch one after another, and a pull request's place in
//! it.

use std::time::{Duration, SystemTime};

use gpui::SharedString;

use crate::Severity;

/// The queue a pull request goes through to merge.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeQueue {
    /// About how long one that's added now takes to merge. `None` when the forge doesn't say.
    pub wait: Option<Duration>,
    /// `None` when it isn't in the queue.
    pub place: Option<QueuePlace>,
    /// How it last left the queue, unless it merged, the person looking took it out, or it's back.
    pub dropped: Option<Dropped>,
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

/// How a pull request left the queue without merging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub at: SystemTime,
    pub why: DropReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropReason {
    ChecksFailed,
    /// The queue stopped waiting for its checks.
    ChecksTookTooLong,
    /// It conflicts with its base, or with one ahead of it.
    Conflicts,
    /// One under it in its stack was dropped.
    Under,
    /// It or one under it in its stack was closed. The forge doesn't say which.
    Closed,
    /// Someone with this name took it out.
    TakenOut(SharedString),
    /// The forge doesn't say, or gives a reason Tarkka doesn't know.
    Other,
}

impl DropReason {
    /// Such as "A check failed".
    pub fn words(&self) -> Option<SharedString> {
        match self {
            Self::ChecksFailed => Some("A check failed".into()),
            Self::ChecksTookTooLong => Some("Its checks took too long".into()),
            Self::Conflicts => Some("It has conflicts".into()),
            Self::Under => Some("One under it was dropped".into()),
            Self::Closed => Some("It or one under it was closed".into()),
            Self::TakenOut(by) => Some(format!("{by} took it out").into()),
            Self::Other => None,
        }
    }

    /// It's only a failure when nobody meant it to leave.
    pub fn severity(&self) -> Severity {
        match self {
            Self::Closed | Self::TakenOut(_) => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

#[cfg(test)]
mod tests;
