//! Reads the merge queue a pull request goes through, its place there, and how it last left.

use std::time::Duration;

use jiff::Timestamp;
use model::{DropReason, Dropped, MergeQueue, QueuePlace};
use serde::Deserialize;

use crate::{
    pages::NodesAnswer,
    pull::{ActorAnswer, login},
};

/// What to read of a pull request, for a [`QueueAnswer`].
pub(crate) const QUEUE: &str = "isMergeQueueEnabled mergeQueue { nextEntryEstimatedTimeToMerge }";

/// The queue of a pull request's own base.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueueAnswer {
    is_merge_queue_enabled: bool,
    merge_queue: Option<WaitAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WaitAnswer {
    /// In seconds, as the entry's is.
    next_entry_estimated_time_to_merge: Option<u64>,
}

/// What to read of a pull request, for an [`InQueueAnswer`].
pub(crate) const IN_QUEUE: &str = "
    mergeQueueEntry { position state estimatedTimeToMerge enqueuer { __typename login } }
    lastQueued: timelineItems(
        last: 1, itemTypes: [ADDED_TO_MERGE_QUEUE_EVENT, REMOVED_FROM_MERGE_QUEUE_EVENT]
    ) {
        nodes { ... on RemovedFromMergeQueueEvent {
            createdAt reason actor { __typename login }
        } }
    }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InQueueAnswer {
    merge_queue_entry: Option<EntryAnswer>,
    last_queued: NodesAnswer<LeftAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryAnswer {
    position: usize,
    state: String,
    estimated_time_to_merge: Option<u64>,
    enqueuer: Option<ActorAnswer>,
}

/// Has nothing in it when the pull request was added last.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LeftAnswer {
    created_at: Option<Timestamp>,
    reason: Option<String>,
    actor: Option<ActorAnswer>,
}

/// `queue` is that of the branch the pull request ends up on, and `me` is the person looking.
pub(crate) fn read(queue: &QueueAnswer, own: InQueueAnswer, me: &str) -> Option<MergeQueue> {
    let place = own.merge_queue_entry.map(|entry| QueuePlace {
        position: Some(entry.position),
        checking: entry.state == "AWAITING_CHECKS",
        left: entry.estimated_time_to_merge.map(Duration::from_secs),
        mine: entry.enqueuer.is_some_and(|by| login(Some(by)) == me),
    });
    if place.is_none() && !queue.is_merge_queue_enabled {
        return None;
    }
    let wait = queue.merge_queue.as_ref();
    let wait = wait.and_then(|queue| queue.next_entry_estimated_time_to_merge);
    let left = own.last_queued.into_iter().next();
    Some(MergeQueue {
        wait: wait.map(Duration::from_secs),
        dropped: left
            .filter(|_| place.is_none())
            .and_then(|left| left.dropped(me)),
        place,
    })
}

impl LeftAnswer {
    /// `None` when it merged, or `me` took it out.
    fn dropped(self, me: &str) -> Option<Dropped> {
        let why = match self.reason.as_deref() {
            Some("merged") => return None,
            Some("failed_checks") => DropReason::ChecksFailed,
            Some("checks_timed_out") => DropReason::ChecksTookTooLong,
            Some("merge_conflict") => DropReason::Conflicts,
            Some("stack_invalidated") => DropReason::Under,
            Some("manual") => {
                let by_bot = self.actor.as_ref().is_some_and(ActorAnswer::is_bot);
                match login(self.actor) {
                    by if by == me => return None,
                    // The queue takes out one that was closed.
                    by if by_bot && by == "github-merge-queue" => DropReason::Closed,
                    by => DropReason::TakenOut(by.into()),
                }
            }
            _ => DropReason::Other,
        };
        let at = self.created_at?.into();
        Some(Dropped { at, why })
    }
}
