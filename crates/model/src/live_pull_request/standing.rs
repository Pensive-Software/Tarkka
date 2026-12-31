//! Merging the pull request, closing it or making it a draft.

use std::rc::Rc;

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, EventEmitter, WeakEntity};

use super::{KnownPullRequest, LivePullRequest};
use crate::{
    ForgeBackend, ForgeProblem, Merge, MergeMethod, MergePlan, PullRequest, PullRequestState,
    PullRequestSummary, StateChange, WriteProblem, clock,
};

/// Something the person asks of the whole pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Change(StateChange),
    Merge(MergeMethod),
}

/// Something the forge hasn't done yet.
pub struct Changing {
    pub asked: Asked,
    /// Why the forge didn't do it. `None` while it's asked.
    pub failed: Option<Error>,
}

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

    /// Does nothing while the forge is asked for something else, and so does [`Self::merge`].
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

    /// Drops that it didn't merge because of newer commits, once the person sees those.
    pub fn forget_newer_commits(&mut self, cx: &mut Context<Self>) {
        let newer = |it: &mut Changing| {
            let failed = it.failed.as_ref().and_then(|why| why.downcast_ref());
            matches!(it.asked, Asked::Merge(_)) && failed == Some(&WriteProblem::NewerCommits)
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
        let failure = match asked {
            Asked::Change(_) => "Couldn't change the pull request",
            Asked::Merge(_) => "Couldn't merge the pull request",
        };
        let asking = this.update(cx, |this, cx| this.call(failure, move |it| ask(it), cx))?;
        let error = match asking.await {
            Ok(method) => return Ok(method),
            Err(error) => error,
        };
        if error.is::<ForgeProblem>() {
            return Err(error);
        }
        // It may have gone through, or been refused because of what someone else did.
        let read = this.update(cx, |this, cx| this.call_read(cx))?.await;
        let went_through = this.update(cx, |this, cx| {
            let Ok(full) = read else { return false };
            let went_through = is_done(asked, &full.pull);
            this.take(full, cx);
            went_through
        })?;
        match went_through {
            true => Ok(None),
            false => Err(error),
        }
    }

    /// Shows it at once, and reads what else that changed, such as which checks have to pass.
    fn did(&mut self, asked: Asked, method: Option<MergeMethod>, cx: &mut Context<Self>) {
        if !is_done(asked, self.known.pull()) {
            match (&mut self.known, asked) {
                (KnownPullRequest::Read(full), Asked::Change(change)) => {
                    Rc::make_mut(full).change(change)
                }
                (KnownPullRequest::Read(full), Asked::Merge(_)) => {
                    Rc::make_mut(full).merge(clock::now())
                }
                (KnownPullRequest::Listed(pull), Asked::Change(change)) => pull.change(change),
                (KnownPullRequest::Listed(pull), Asked::Merge(_)) => {
                    pull.state = PullRequestState::Merged
                }
            }
            cx.emit(StateChanged);
        }
        if let Some(method) = method {
            cx.emit(MergedWith(method));
        }
        self.read(cx).detach();
    }

    /// Call it with everything that's read, before that's known. A change that failed is no longer
    /// worth telling of once it was done some other way.
    pub(super) fn find_change(&mut self, full: &PullRequest, cx: &mut Context<Self>) {
        self.changing
            .take_if(|changing| changing.failed.is_some() && is_done(changing.asked, &full.pull));
        let known = self.known.pull();
        if (known.state, known.draft) != (full.pull.state, full.pull.draft) {
            cx.emit(StateChanged);
        }
    }
}

/// Also when it no longer applies, such as closing one that merged.
fn is_done(asked: Asked, pull: &PullRequestSummary) -> bool {
    match asked {
        Asked::Change(change) => !StateChange::open_to(pull).contains(&change),
        Asked::Merge(_) => !pull.is_up_for_review(),
    }
}

#[cfg(test)]
mod tests;
