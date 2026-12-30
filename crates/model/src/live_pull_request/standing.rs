//! Making the pull request a draft, closing it, and taking either back.

use std::rc::Rc;

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, EventEmitter, WeakEntity};

use super::{KnownPullRequest, LivePullRequest};
use crate::{ForgeBackend, ForgeProblem, PullRequest, PullRequestSummary, StateChange};

/// A change the forge doesn't have yet.
pub struct Changing {
    pub change: StateChange,
    /// Why the forge didn't take it. `None` while it's asked.
    pub failed: Option<Error>,
}

/// It was closed, merged, made a draft or the like, here or elsewhere.
pub(crate) struct StateChanged;

impl EventEmitter<StateChanged> for LivePullRequest {}

impl LivePullRequest {
    pub fn changing(&self) -> Option<&Changing> {
        self.changing.as_ref()
    }

    /// Does nothing while the forge is asked for another change.
    pub fn change_state(&mut self, change: StateChange, cx: &mut Context<Self>) {
        if (self.changing.as_ref()).is_some_and(|changing| changing.failed.is_none()) {
            return;
        }
        self.changing = Some(Changing {
            change,
            failed: None,
        });
        cx.notify();
        self.queue.push(
            async move |this, cx| {
                let changed = Self::try_changing(&this, change, cx).await;
                this.update(cx, |this, cx| {
                    let took_it = changed.is_ok();
                    this.changing = changed.err().map(|error| Changing {
                        change,
                        failed: Some(error),
                    });
                    if took_it {
                        this.changed_state(change, cx);
                    }
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
    }

    async fn try_changing(
        this: &WeakEntity<Self>,
        change: StateChange,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let changing = this.update(cx, |this, cx| {
            let pull = this.known.pull().id.clone();
            let ask = move |forge: &(dyn ForgeBackend + 'static)| forge.change_state(&pull, change);
            this.call("Couldn't change the pull request", ask, cx)
        })?;
        let Err(error) = changing.await else {
            return Ok(());
        };
        if error.is::<ForgeProblem>() {
            return Err(error);
        }
        // It may have gone through, or been refused because of what someone else did.
        let read = this.update(cx, |this, cx| this.call_read(cx))?.await;
        let went_through = this.update(cx, |this, cx| {
            let Ok(full) = read else { return false };
            let went_through = is_made(change, &full.pull);
            this.take(full, cx);
            went_through
        })?;
        match went_through {
            true => Ok(()),
            false => Err(error),
        }
    }

    /// Shows it at once, and reads what else that changed, such as which checks have to pass.
    fn changed_state(&mut self, change: StateChange, cx: &mut Context<Self>) {
        if !is_made(change, self.known.pull()) {
            match &mut self.known {
                KnownPullRequest::Read(full) => Rc::make_mut(full).change(change),
                KnownPullRequest::Listed(pull) => pull.change(change),
            }
            cx.emit(StateChanged);
        }
        self.read(cx).detach();
    }

    /// Call it with everything that's read, before that's known. A change that failed is no longer
    /// worth telling of once it was made some other way.
    pub(super) fn find_change(&mut self, full: &PullRequest, cx: &mut Context<Self>) {
        self.changing
            .take_if(|changing| changing.failed.is_some() && is_made(changing.change, &full.pull));
        let known = self.known.pull();
        if (known.state, known.draft) != (full.pull.state, full.pull.draft) {
            cx.emit(StateChanged);
        }
    }
}

/// Also when it no longer applies, such as closing one that merged.
fn is_made(change: StateChange, pull: &PullRequestSummary) -> bool {
    !StateChange::open_to(pull).contains(&change)
}

#[cfg(test)]
mod tests;
