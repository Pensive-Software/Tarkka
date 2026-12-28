//! Resolving the threads of a pull request and reopening them, which shows before the forge
//! answers.

use std::rc::Rc;

use anyhow::Error;
use gpui::{Context, Task};

use super::{KnownPullRequest, LivePullRequest};
use crate::{ForgeId, PullRequest};

/// A thread that the forge doesn't have as the person wants it yet.
pub(super) struct Resolving {
    thread: ForgeId,
    resolved: bool,
    /// Why the forge didn't take it. The thread is as it was until they try again.
    failed: Option<Error>,
}

impl LivePullRequest {
    /// Resolves a thread, or reopens it.
    pub fn set_resolved(&mut self, thread: &ForgeId, resolved: bool, cx: &mut Context<Self>) {
        self.show_resolved(thread, resolved);
        cx.notify();
        let known = self.resolving.iter_mut().find(|it| it.thread == *thread);
        if let Some(known) = known {
            known.resolved = resolved;
            // The call that's running goes on until the forge has it like this.
            if known.failed.take().is_none() {
                return;
            }
        } else {
            self.resolving.push(Resolving {
                thread: thread.clone(),
                resolved,
                failed: None,
            });
        }
        let thread = thread.clone();
        self.queue.push(
            async move |this, cx| {
                while let Ok(Some((sent, call))) = this.update(cx, |this, cx| {
                    let resolved = this.resolving_to(&thread)?;
                    Some((resolved, this.call_resolve(&thread, resolved, cx)))
                }) {
                    let answer = call.await;
                    this.update(cx, |this, cx| {
                        this.resolve_answered(&thread, sent, answer, cx)
                    })
                    .ok();
                }
            },
            cx,
        );
    }

    /// Why a thread isn't resolved, or isn't reopened, once the forge didn't take that.
    pub fn not_resolved(&self, thread: &ForgeId) -> Option<&Error> {
        let known = self.resolving.iter().find(|it| it.thread == *thread)?;
        known.failed.as_ref()
    }

    /// Has `full` show the threads as the person wants them, while the forge is still told.
    pub(super) fn keep_resolving(&mut self, full: &mut PullRequest) {
        self.resolving.retain(|it| {
            let thread = (full.threads.iter_mut())
                .find(|thread| (thread.on_forge.as_ref()).is_some_and(|on| on.id == it.thread));
            let Some(thread) = thread else {
                return false;
            };
            if it.failed.is_some() {
                return thread.resolved != it.resolved;
            }
            thread.resolved = it.resolved;
            true
        });
    }

    /// `None` when there's nothing left to tell the forge.
    fn resolving_to(&self, thread: &ForgeId) -> Option<bool> {
        let known = self.resolving.iter().find(|it| it.thread == *thread)?;
        known.failed.is_none().then_some(known.resolved)
    }

    #[cfg(any(test, feature = "fixtures"))]
    pub(super) fn last_resolving(&self) -> Option<(ForgeId, bool)> {
        let last = self.resolving.last()?;
        Some((last.thread.clone(), last.resolved))
    }

    fn call_resolve(
        &self,
        thread: &ForgeId,
        resolved: bool,
        cx: &mut Context<Self>,
    ) -> Task<anyhow::Result<()>> {
        let failed = match resolved {
            true => "Couldn't resolve the comment",
            false => "Couldn't reopen the comment",
        };
        let thread = thread.clone();
        self.call(
            failed,
            move |forge| forge.set_resolved(&thread, resolved),
            cx,
        )
    }

    pub(super) fn resolve_answered(
        &mut self,
        thread: &ForgeId,
        sent: bool,
        answer: anyhow::Result<()>,
        cx: &mut Context<Self>,
    ) {
        let at = self.resolving.iter().position(|it| it.thread == *thread);
        // They changed their mind meanwhile, so the forge is told that next.
        let Some(at) = at.filter(|&at| self.resolving[at].resolved == sent) else {
            return;
        };
        match answer {
            Ok(()) => {
                self.resolving.remove(at);
            }
            Err(error) => {
                self.resolving[at].failed = Some(error);
                self.show_resolved(thread, !sent);
            }
        }
        cx.notify();
    }

    fn show_resolved(&mut self, thread: &ForgeId, resolved: bool) {
        let KnownPullRequest::Read(full) = &mut self.known else {
            return;
        };
        let threads = Rc::make_mut(full).threads.iter_mut();
        let mut on_forge =
            threads.filter(|it| it.on_forge.as_ref().is_some_and(|on| on.id == *thread));
        if let Some(thread) = on_forge.next() {
            thread.resolved = resolved;
        }
    }
}
