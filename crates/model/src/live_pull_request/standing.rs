//! Merging the pull request, adding it to the merge queue, closing it or making it a draft.

use std::rc::Rc;

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, EventEmitter, WeakEntity};
use web_time::Instant;

use super::{KnownPullRequest, LivePullRequest};
use crate::{
    Claim, Dropped, ForgeBackend, ForgeProblem, Merge, MergeMethod, MergePlan, Notice, Notices,
    Origin, PullRequest, PullRequestState, PullRequestSummary, QueuePlace, StateChange,
    WriteProblem, clock,
};

/// Something the person asks of the whole pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Change(StateChange),
    Merge(MergeMethod),
    /// To merge through the queue.
    Enqueue,
}

impl Asked {
    /// Whether it's to merge, now or through the queue.
    pub fn merges(self) -> bool {
        matches!(self, Asked::Merge(_) | Asked::Enqueue)
    }
}

/// Something the forge hasn't done yet.
pub struct Changing {
    pub asked: Asked,
    /// Why the forge didn't do it. `None` while it's asked.
    pub failed: Option<Error>,
}

/// The person's pull request merged or is in the merge queue now, because they asked.
pub struct MergeTaken;

impl EventEmitter<MergeTaken> for LivePullRequest {}

/// It was closed, merged, made a draft or the like, here or elsewhere.
pub(crate) struct StateChanged;

impl EventEmitter<StateChanged> for LivePullRequest {}

/// The person merged it.
pub(crate) struct MergedWith(pub MergeMethod);

impl EventEmitter<MergedWith> for LivePullRequest {}

impl LivePullRequest {
    pub fn changing(&self) -> Option<&Changing> {
        self.changing.as_ref()
    }

    /// A claim on how merging it goes, for a control that says so.
    pub fn claim_merge(&self) -> Claim {
        self.merge_claims.claim(())
    }

    /// Does nothing while the forge is asked for something else, and so do the others here.
    pub fn change_state(&mut self, change: StateChange, cx: &mut Context<Self>) {
        let pull = self.known.pull().id.clone();
        let ask = move |forge: &dyn ForgeBackend| forge.change_state(&pull, change).map(|()| None);
        self.ask(Asked::Change(change), ask, cx);
    }

    /// As [`ForgeBackend::merge`] does.
    pub fn merge(&mut self, plan: MergePlan, merge: Merge, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let asked = Asked::Merge(merge.method);
        let ask = move |forge: &dyn ForgeBackend| forge.merge(&repository, &plan, &merge);
        self.ask(asked, ask, cx);
    }

    /// As [`ForgeBackend::enqueue`] does.
    pub fn enqueue(&mut self, plan: MergePlan, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        let ask = move |forge: &dyn ForgeBackend| forge.enqueue(&repository, &plan).map(|()| None);
        self.ask(Asked::Enqueue, ask, cx);
    }

    /// Drops that it didn't merge because of newer commits, once the person sees those.
    pub fn forget_newer_commits(&mut self, cx: &mut Context<Self>) {
        let newer = |it: &mut Changing| {
            let failed = it.failed.as_ref().and_then(|why| why.downcast_ref());
            it.asked.merges() && failed == Some(&WriteProblem::NewerCommits)
        };
        if self.changing.take_if(newer).is_some() {
            cx.notify();
        }
    }

    /// `ask` gives the method it merged by, if it did and that's known.
    fn ask(
        &mut self,
        asked: Asked,
        ask: impl FnOnce(&dyn ForgeBackend) -> Result<Option<MergeMethod>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if (self.changing.as_ref()).is_some_and(|changing| changing.failed.is_none()) {
            return;
        }
        self.changing = Some(Changing {
            asked,
            failed: None,
        });
        cx.notify();
        self.queue.push(
            async move |this, cx| {
                let done = Self::try_asking(&this, asked, ask, cx).await;
                this.update(cx, |this, cx| {
                    this.changing = None;
                    match done {
                        Ok(method) => this.did(asked, method, cx),
                        Err(error) => {
                            this.report_refusal(asked, &error, cx);
                            this.changing = Some(Changing {
                                asked,
                                failed: Some(error),
                            })
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
    }

    async fn try_asking(
        this: &WeakEntity<Self>,
        asked: Asked,
        ask: impl FnOnce(&dyn ForgeBackend) -> Result<Option<MergeMethod>> + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Result<Option<MergeMethod>> {
        let asking = this.update(cx, |this, cx| this.backend.ask(move |it| ask(it), cx))?;
        let error = match asking.await {
            Ok(method) => return Ok(method),
            Err(error) => error,
        };
        if error.is::<ForgeProblem>() {
            return Err(error);
        }
        // It may have gone through, or been refused because of what someone else did.
        let read = this.update(cx, |this, cx| {
            let is_unanswered = error.downcast_ref() == Some(&WriteProblem::Unanswered);
            if asked == Asked::Enqueue && is_unanswered {
                let now = cx.background_executor().now();
                this.rereading.expect_place(false, now);
            }
            this.call_read(cx)
        })?;
        let read = read.await;
        let went_through = this.update(cx, |this, cx| match read {
            Ok(full) => {
                this.take(full, cx);
                let closed = this.known.pull().state == PullRequestState::Closed;
                this.is_done(asked) && !(asked.merges() && closed)
            }
            Err(error) => {
                this.keep_rereading_despite(&error, cx);
                false
            }
        })?;
        match went_through {
            true => Ok(None),
            false => Err(error),
        }
    }

    fn report_refusal(&self, asked: Asked, error: &Error, cx: &mut Context<Self>) {
        let number = self.known.pull().number;
        let title = match asked {
            Asked::Change(_) => "Couldn't change the pull request".into(),
            Asked::Merge(_) => format!("Couldn't merge #{number}"),
            Asked::Enqueue => format!("Couldn't add #{number} to the merge queue"),
        };
        let notice = Notice::failed(title, Origin::Forge, error);
        let shown = !asked.merges() || self.merge_claims.claimed(&());
        Notices::global(cx).update(cx, |notices, cx| match shown {
            true => notices.replace_shown(notice, cx),
            false => notices.report(notice, cx),
        });
    }

    /// Toasts that it merged, or is in the queue, unless a control says so.
    fn announce_merge(&self, asked: Asked, cx: &mut Context<Self>) {
        cx.emit(MergeTaken);
        if self.merge_claims.claimed(&()) {
            return;
        }
        let pull = self.known.pull();
        let done = match asked {
            Asked::Enqueue => "Queued",
            _ => "Merged",
        };
        let notice = Notice {
            detail: Some(pull.title.clone().into()),
            ..Notice::done(format!("{done} #{}", pull.number), Origin::Forge)
        };
        Notices::post(notice, cx);
    }

    /// Shows it at once, and reads what else that changed, such as which checks have to pass.
    fn did(&mut self, asked: Asked, method: Option<MergeMethod>, cx: &mut Context<Self>) {
        if !self.is_done(asked) {
            match (&mut self.known, asked) {
                (KnownPullRequest::Read(full), Asked::Change(change)) => {
                    Rc::make_mut(full).change(change)
                }
                (KnownPullRequest::Read(full), Asked::Merge(_)) => {
                    Rc::make_mut(full).merge(clock::now())
                }
                (KnownPullRequest::Read(full), Asked::Enqueue) => Rc::make_mut(full).enqueue(),
                (KnownPullRequest::Listed(pull), Asked::Change(change)) => pull.change(change),
                (KnownPullRequest::Listed(pull), Asked::Merge(_)) => {
                    pull.state = PullRequestState::Merged
                }
                // Its list doesn't have the queue.
                (KnownPullRequest::Listed(_), Asked::Enqueue) => {}
            }
            cx.emit(StateChanged);
        }
        if let Some(method) = method {
            cx.emit(MergedWith(method));
        }
        if asked.merges() {
            self.announce_merge(asked, cx);
        }
        match asked {
            Asked::Enqueue => {
                let now = cx.background_executor().now();
                self.rereading.expect_place(true, now)
            }
            // It stays in the queue.
            Asked::Change(StateChange::MarkReady | StateChange::ConvertToDraft) => {}
            _ => self.rereading.expect_no_place(),
        }
        self.read(cx).detach();
    }

    /// Call it with everything that's read, before that's known. A change that failed is no longer
    /// worth telling of once it was done some other way.
    pub(super) fn find_change(&mut self, full: &PullRequest, cx: &mut Context<Self>) {
        self.changing
            .take_if(|it| it.failed.is_some() && is_done(it.asked, &full.pull, full.queued()));
        let known = self.known.pull();
        if (known.state, known.draft) != (full.pull.state, full.pull.draft) {
            cx.emit(StateChanged);
        }
    }

    fn is_done(&self, asked: Asked) -> bool {
        let queued = self.known.full().and_then(|full| full.queued());
        is_done(asked, self.known.pull(), queued)
    }

    /// Call it with everything that's read, before that's known. Shows a toast when what the person
    /// added to the merge queue was dropped from it, wherever they are by now.
    pub(super) fn toast_drop(&self, full: &PullRequest, cx: &mut Context<Self>) {
        let queued = self.known.full().and_then(|known| known.queued());
        let is_mine = queued.is_some_and(|place| place.mine) || self.rereading.expects_place();
        let closes_it = |it: &Changing| it.asked == Asked::Change(StateChange::Close);
        let is_expected = match full.pull.state {
            PullRequestState::Open => false,
            PullRequestState::Merged => true,
            PullRequestState::Closed => self.changing.as_ref().is_some_and(closes_it),
        };
        if is_mine
            && !is_expected
            && let Some(dropped) = self.dropped_since(full)
        {
            let notice = Notice {
                severity: dropped.why.severity(),
                origin: Origin::Forge,
                title: format!("#{} was dropped from the merge queue", full.pull.number).into(),
                detail: dropped.why.words().map(Into::into),
            };
            Notices::toast(notice, cx);
        }
    }

    /// How it left the queue, unless that's known from before it was added again.
    fn dropped_since<'a>(&self, full: &'a PullRequest) -> Option<&'a Dropped> {
        let known = self.known.full().and_then(|known| known.queue.as_ref());
        let dropped = full.queue.as_ref()?.dropped.as_ref()?;
        (known?.dropped.as_ref() != Some(dropped)).then_some(dropped)
    }

    /// Has `full` in the queue for the first few reads after the person added it, though the forge
    /// doesn't show it there yet.
    pub(super) fn keep_queued(&mut self, full: &mut PullRequest, now: Instant) {
        let place_missing = full.queue.as_ref().is_some_and(|it| it.place.is_none())
            && full.pull.state == PullRequestState::Open
            && self.dropped_since(full).is_none();
        if self.rereading.keep_late_place(place_missing, now) {
            full.enqueue();
        }
    }
}

/// Also when it no longer applies, such as closing one that merged.
fn is_done(asked: Asked, pull: &PullRequestSummary, queued: Option<QueuePlace>) -> bool {
    let is_open = pull.state == PullRequestState::Open;
    match asked {
        // It isn't offered in the merge queue, where it still would change something.
        Asked::Change(StateChange::ConvertToDraft) => pull.draft || !is_open,
        Asked::Change(change) => !StateChange::open_to(pull, queued.is_some()).contains(&change),
        Asked::Merge(_) => !is_open,
        Asked::Enqueue => queued.is_some() || !is_open,
    }
}

#[cfg(test)]
mod tests;
