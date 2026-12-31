//! Reads the merge queue a pull request goes through, and its place there.

use std::time::Duration;

use model::{MergeQueue, QueuePlace};
use serde::Deserialize;

use crate::pull::{ActorAnswer, login};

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
pub(crate) const IN_QUEUE: &str =
    "mergeQueueEntry { position state estimatedTimeToMerge enqueuer { __typename login } }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InQueueAnswer {
    merge_queue_entry: Option<EntryAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryAnswer {
    position: usize,
    state: String,
    estimated_time_to_merge: Option<u64>,
    enqueuer: Option<ActorAnswer>,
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
    Some(MergeQueue {
        wait: wait.map(Duration::from_secs),
        place,
    })
}
