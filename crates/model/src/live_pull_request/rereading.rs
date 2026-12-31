//! Reading the pull request again by itself, while the forge works out whether it conflicts or while
//! it's in the merge queue. GitHub only starts on the first once someone asks, and takes a few
//! seconds.

use std::{
    mem::{self, Discriminant},
    rc::Rc,
    time::Duration,
};

use anyhow::Error;
use gpui::{Context, Task};
use web_time::Instant;

use super::{LivePullRequest, SAVE_AGAIN_AFTER, again_after};
use crate::{ForgeProblem, Mergeable};

const REREAD_AFTER: Duration = Duration::from_secs(3);
/// GitHub never works it out for some, such as one on top of another that conflicts.
const MOST_REREADS: usize = 3;
const REREAD_QUEUED_EVERY: Duration = Duration::from_secs(60);
/// How long after it was added the forge may still show no place for it in the queue.
const PLACE_SHOWS_WITHIN: Duration = Duration::from_secs(60);
/// It most likely shows this soon, so until then it's read again more often.
const PLACE_LIKELY_WITHIN: Duration = Duration::from_secs(9);

#[derive(Default)]
pub(super) struct Rereading {
    /// How often it was read again since the forge last knew whether it conflicts, or a page
    /// last opened.
    rereads: usize,
    /// Set while its place in the queue may still show.
    place: Option<ExpectedPlace>,
    /// Set when the last read failed.
    failed: Option<FailureKind>,
    _next: Option<Task<()>>,
}

struct ExpectedPlace {
    /// Whether the forge said that it added it. Otherwise it never answered.
    added: bool,
    since: Instant,
}

/// `None` for something other than a [`ForgeProblem`].
type FailureKind = Option<Discriminant<ForgeProblem>>;

fn kind_of(error: &Error) -> FailureKind {
    error.downcast_ref().map(mem::discriminant)
}

impl Rereading {
    /// Call it once the person asked to add it to the queue. `added` is whether the forge said it did.
    pub fn expect_place(&mut self, added: bool, since: Instant) {
        self.place = Some(ExpectedPlace { added, since });
    }

    pub fn expect_no_place(&mut self) {
        self.place = None;
    }

    pub fn expects_place(&self) -> bool {
        self.place.is_some()
    }

    /// Call it for each read. `place_missing` is whether that shows no place, though it could still get
    /// one. Stops expecting the place once it shows or is too late. Gives whether it's in the queue
    /// though its place is missing.
    pub fn keep_late_place(&mut self, place_missing: bool, now: Instant) -> bool {
        self.place
            .take_if(|place| !place_missing || now - place.since >= PLACE_SHOWS_WITHIN);
        self.place.as_ref().is_some_and(|place| place.added)
    }

    /// Whether an error is like the one of the last read.
    pub fn failed_like(&self) -> impl Fn(&Error) -> bool + 'static {
        let failed = self.failed;
        move |error| failed == Some(kind_of(error))
    }
}

/// A page that shows the pull request has one of these for as long as it does.
#[derive(Clone, Default)]
pub struct OpenPage(Rc<()>);

impl LivePullRequest {
    /// Keep what this gives for as long as the page shows the pull request. Once every page is closed,
    /// rereading stops, unless the person added the pull request to the merge queue. Opening a page
    /// starts the count of rereads over.
    pub fn page_opened(&mut self) -> OpenPage {
        self.rereading.rereads = 0;
        self.pages.clone()
    }

    fn is_on_a_page(&self) -> bool {
        Rc::strong_count(&self.pages.0) > 1
    }

    /// Call it once something was read.
    pub(super) fn keep_rereading(&mut self, cx: &mut Context<Self>) {
        self.rereading.failed = None;
        self.reread_after(Duration::ZERO, cx);
    }

    /// Call it when it couldn't be read. Without any hope that it can be later, it isn't read again.
    pub(super) fn keep_rereading_despite(&mut self, error: &Error, cx: &mut Context<Self>) {
        self.rereading.failed = Some(kind_of(error));
        let wait = match error.is::<ForgeProblem>() {
            true => again_after(error),
            false => Some(SAVE_AGAIN_AFTER),
        };
        if let Some(wait) = wait {
            self.reread_after(wait, cx);
        }
    }

    /// Reads it again after `least` or later, if there's still something to wait for.
    fn reread_after(&mut self, least: Duration, cx: &mut Context<Self>) {
        let full = self.known.full();
        let queued = full.and_then(|full| full.queued());
        let unknown = full.is_some_and(|full| full.mergeable == Some(Mergeable::Unknown));
        if queued.is_some() {
            self.rereading.rereads = 0;
        }
        let after = match (queued, &self.rereading.place) {
            (_, Some(place)) => match cx.background_executor().now() - place.since {
                passed if passed < PLACE_LIKELY_WITHIN => REREAD_AFTER,
                passed => PLACE_SHOWS_WITHIN.saturating_sub(passed).max(REREAD_AFTER),
            },
            (Some(_), None) => REREAD_QUEUED_EVERY,
            (None, None) if !unknown => {
                self.rereading = Rereading::default();
                return;
            }
            (None, None) if self.rereading.rereads == MOST_REREADS => return,
            (None, None) => {
                self.rereading.rereads += 1;
                REREAD_AFTER
            }
        };
        let after = after.max(least);
        self.rereading._next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| {
                let queued = this.known.full().and_then(|full| full.queued());
                let waited_for =
                    queued.is_some_and(|place| place.mine) || this.rereading.expects_place();
                match this.is_on_a_page() || waited_for {
                    true => this.refresh(cx),
                    false => this.rereading = Rereading::default(),
                }
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests;
