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

const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(3);
/// GitHub never works it out for some, such as one on top of another that conflicts.
const MOST_LOOKS: usize = 3;
const FOLLOW_QUEUE_EVERY: Duration = Duration::from_secs(60);
/// How long after it was added the forge may still show no place for it in the queue.
const PLACE_SHOWS_WITHIN: Duration = Duration::from_secs(60);
/// It most likely shows this soon, so until then it's looked for more often.
const PLACE_LIKELY_WITHIN: Duration = Duration::from_secs(9);

#[derive(Default)]
pub(super) struct Looking {
    /// How often it was read again since the forge last knew, or a page last opened.
    looks: usize,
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

impl Looking {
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

    /// Call it for each read. `without` is whether it shows no place, though it could still get one.
    /// Gives whether it's in the queue all the same.
    pub fn is_only_late(&mut self, without: bool, now: Instant) -> bool {
        self.place
            .take_if(|place| !without || now - place.since >= PLACE_SHOWS_WITHIN);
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
pub struct OnPage(Rc<()>);

impl LivePullRequest {
    /// Have it for as long as a page shows the pull request. Without any, it stops looking, unless the
    /// person added it to the merge queue. Each new one has it look again.
    pub fn on_page(&mut self) -> OnPage {
        self.looking.looks = 0;
        self.pages.clone()
    }

    /// Call it once something was read.
    pub(super) fn keep_looking(&mut self, cx: &mut Context<Self>) {
        self.looking.failed = None;
        self.look_after(Duration::ZERO, cx);
    }

    /// Call it when it couldn't be read. Without any hope that it can be later, it stops looking.
    pub(super) fn keep_looking_despite(&mut self, error: &Error, cx: &mut Context<Self>) {
        self.looking.failed = Some(kind_of(error));
        let wait = match error.is::<ForgeProblem>() {
            true => again_after(error),
            false => Some(SAVE_AGAIN_AFTER),
        };
        if let Some(wait) = wait {
            self.look_after(wait, cx);
        }
    }

    /// Reads it again after `least` or later, if there's still something to look for.
    fn look_after(&mut self, least: Duration, cx: &mut Context<Self>) {
        let full = self.known.full();
        let queued = full.and_then(|full| full.queued());
        let unknown = full.is_some_and(|full| full.mergeable == Some(Mergeable::Unknown));
        if queued.is_some() {
            self.looking.looks = 0;
        }
        let after = match (queued, &self.looking.place) {
            (_, Some(place)) => match cx.background_executor().now() - place.since {
                passed if passed < PLACE_LIKELY_WITHIN => LOOK_AGAIN_AFTER,
                passed => PLACE_SHOWS_WITHIN
                    .saturating_sub(passed)
                    .max(LOOK_AGAIN_AFTER),
            },
            (Some(_), None) => FOLLOW_QUEUE_EVERY,
            (None, None) if !unknown => {
                self.looking = Looking::default();
                return;
            }
            (None, None) if self.looking.looks == MOST_LOOKS => return,
            (None, None) => {
                self.looking.looks += 1;
                LOOK_AGAIN_AFTER
            }
        };
        let after = after.max(least);
        self.looking._next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| {
                let on_page = Rc::strong_count(&this.pages.0) > 1;
                let queued = this.known.full().and_then(|full| full.queued());
                let waited_for =
                    queued.is_some_and(|place| place.mine) || this.looking.expects_place();
                match on_page || waited_for {
                    true => this.refresh(cx),
                    false => this.looking = Looking::default(),
                }
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests;
