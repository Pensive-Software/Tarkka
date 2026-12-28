//! Replying to the threads of a pull request: what's written of each reply, and sending it, which
//! never happens twice.

use std::{collections::HashSet, fmt, rc::Rc};

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, WeakEntity};

use super::{KnownPullRequest, LivePullRequest, thread_of};
use crate::{
    CommentOnForge, ForgeId, PullRequest, ReviewComment, ReviewThread, UnsentComment, WriteProblem,
};

/// What was sent before without an answer did arrive, and the reply has changed since.
#[derive(Debug)]
pub struct ArrivedBefore;

impl fmt::Display for ArrivedBefore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the last try arrived")
    }
}

impl std::error::Error for ArrivedBefore {}

/// A reply that's being written, which stays until it's sent, given up or Tarkka quits.
pub struct DraftReply {
    pub thread: ForgeId,
    pub text: String,
    /// Whether it's on its way, and shows in the thread meanwhile.
    pub sending: bool,
    /// Why the last try failed.
    pub failed: Option<Error>,
    /// Whether the last try was to go out with the review.
    in_review: bool,
    /// The thread without what was said in it, for once it's gone.
    on: ReviewThread,
    /// What was sent without an answer, so the forge may have it.
    maybe: Option<Attempt>,
}

struct Attempt {
    text: String,
    /// What had been said in the thread before.
    known: HashSet<ForgeId>,
}

impl Attempt {
    fn is_in(&self, full: &mut PullRequest, thread: &ForgeId) -> bool {
        let me = full.me.clone();
        let said = thread_of(full, thread).into_iter();
        said.flat_map(|thread| &thread.comments).any(|comment| {
            let on_forge = comment.on_forge.as_ref();
            let is_new = on_forge.is_some_and(|it| !self.known.contains(&it.id));
            is_new && me == comment.author && comment.text.trim() == self.text
        })
    }
}

impl DraftReply {
    /// Whether the last try may have worked all the same. Another one looks for it first.
    pub fn is_unsure(&self) -> bool {
        self.maybe.is_some()
    }

    fn outgoing(&self) -> &str {
        self.text.trim()
    }

    fn show_in(&self, full: &mut PullRequest) {
        let said = ReviewComment::local(full.me.to_string(), self.outgoing());
        if let Some(thread) = thread_of(full, &self.thread) {
            thread.comments.push(said);
        }
    }

    /// `me` is the name of the person who wrote it.
    pub(super) fn unsent(&self, me: &str) -> Option<UnsentComment> {
        let said = ReviewComment::local(me, self.outgoing());
        (!self.outgoing().is_empty()).then(|| UnsentComment {
            thread: ReviewThread {
                comments: vec![said],
                ..self.on.clone()
            },
            code: None,
            included: true,
            changes: None,
        })
    }
}

impl LivePullRequest {
    pub fn replies(&self) -> &[DraftReply] {
        &self.replies
    }

    pub fn reply_to(&self, thread: &ForgeId) -> Option<&DraftReply> {
        self.replies.iter().find(|reply| reply.thread == *thread)
    }

    fn reply_mut(&mut self, thread: &ForgeId) -> Option<&mut DraftReply> {
        let mut replies = self.replies.iter_mut();
        replies.find(|reply| reply.thread == *thread)
    }

    /// Whether a reply that's sent now goes out with the person's review, instead of at once.
    pub fn replies_wait(&self) -> bool {
        !self.review.sending && self.waiting() > 0
    }

    /// The replies on the forge that wait for the review.
    pub(super) fn waiting_replies(&self) -> impl Iterator<Item = &CommentOnForge> {
        let full = self.known.full().into_iter();
        let comments = full.flat_map(|full| &full.threads);
        let comments = comments.flat_map(|thread| &thread.comments);
        let on_forge = comments.filter_map(|comment| comment.on_forge.as_ref());
        on_forge.filter(|comment| comment.pending)
    }

    /// Has the reply to `thread` say `text`, and starts one if there's none.
    pub fn write_reply(&mut self, thread: &ForgeId, text: String, cx: &mut Context<Self>) {
        if let Some(reply) = self.reply_mut(thread) {
            reply.text = text;
        } else if let Some(on) = self.known_thread(thread) {
            let on = ReviewThread::local(on.path.clone(), on.place.clone(), Vec::new());
            self.replies.push(DraftReply {
                thread: thread.clone(),
                text,
                sending: false,
                failed: None,
                in_review: false,
                on,
                maybe: None,
            });
        }
        cx.notify();
    }

    /// Gives up the reply to `thread`. It can still be [put back](Self::put_reply_back).
    pub fn take_reply(&mut self, thread: &ForgeId, cx: &mut Context<Self>) -> Option<DraftReply> {
        let at = self.replies.iter().position(|it| it.thread == *thread)?;
        cx.notify();
        Some(self.replies.remove(at))
    }

    /// Does nothing when another has been started since.
    pub fn put_reply_back(&mut self, reply: DraftReply, cx: &mut Context<Self>) {
        if self.reply_to(&reply.thread).is_none() {
            self.replies.push(reply);
            cx.notify();
        }
    }

    /// Sends the reply to `thread`, which shows there at once.
    pub fn send_reply(&mut self, thread: &ForgeId, cx: &mut Context<Self>) {
        self.send_reply_in(thread, self.replies_wait(), cx);
    }

    /// Tries again to save the replies that were to go out with the review, and still are.
    pub(super) fn try_failed_replies_again(&mut self, cx: &mut Context<Self>) {
        for thread in self.failed_replies().cloned().collect::<Vec<_>>() {
            self.send_reply_in(&thread, true, cx);
        }
    }

    fn send_reply_in(&mut self, thread: &ForgeId, in_review: bool, cx: &mut Context<Self>) {
        let mut replies = self.replies.iter_mut();
        let Some(reply) = replies.find(|reply| reply.thread == *thread) else {
            return;
        };
        if reply.sending || reply.outgoing().is_empty() {
            return;
        }
        reply.sending = true;
        reply.in_review = in_review;
        reply.failed = None;
        if let KnownPullRequest::Read(full) = &mut self.known {
            reply.show_in(Rc::make_mut(full));
        }
        cx.notify();
        let thread = thread.clone();
        self.queue.push(
            async move |this, cx| {
                let tried = Self::try_replying(&this, &thread, cx).await;
                this.update(cx, |this, cx| this.reply_ended(&thread, tried.err(), cx))
                    .ok();
            },
            cx,
        );
    }

    async fn try_replying(
        this: &WeakEntity<Self>,
        thread: &ForgeId,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        let unsure = |this: &Self| this.reply_to(thread).is_some_and(DraftReply::is_unsure);
        if this.read_with(cx, |this, _| unsure(this))? {
            let read = this.update(cx, |this, cx| this.call_read(cx))?.await?;
            let arrived = this.update(cx, |this, cx| {
                this.take(read, cx);
                let reply = this.reply_mut(thread);
                reply.is_none_or(|reply| reply.maybe.take().is_none())
            })?;
            if arrived {
                // What's been written since is for the person to send, now that they can see this.
                let more = this.read_with(cx, |this, _| this.reply_to(thread).is_some())?;
                return if more {
                    Err(ArrivedBefore.into())
                } else {
                    Ok(())
                };
            }
        }
        let sending = this.update(cx, |this, cx| {
            let known = this.known_thread(thread).into_iter();
            let known = known.flat_map(|thread| &thread.comments);
            let known = known.filter_map(|it| Some(it.on_forge.as_ref()?.id.clone()));
            let known = known.collect();
            let reply = this.reply_to(thread)?;
            let (text, in_review) = (reply.outgoing().to_string(), reply.in_review);
            let attempt = Attempt {
                text: text.clone(),
                known,
            };
            let (pull, thread) = (this.known.pull().id.clone(), thread.clone());
            let call = this.call(
                "Couldn't send your reply",
                move |forge| forge.reply(&pull, &thread, &text, in_review),
                cx,
            );
            Some((attempt, call))
        })?;
        let Some((attempt, call)) = sending else {
            return Ok(());
        };
        let error = match call.await {
            Ok(said) => {
                return this.update(cx, |this, _| {
                    this.replies.retain(|reply| reply.thread != *thread);
                    if let Some(thread) = this.known_thread(thread) {
                        thread.comments.retain(|comment| comment.on_forge.is_some());
                        thread.comments.push(said);
                    }
                });
            }
            Err(error) => error,
        };
        if error.downcast_ref() != Some(&WriteProblem::Unanswered) {
            return Err(error);
        }
        let read = this.update(cx, |this, cx| {
            if let Some(reply) = this.reply_mut(thread) {
                reply.maybe = Some(attempt);
            }
            this.call_read(cx)
        })?;
        let read = read.await;
        this.update(cx, |this, cx| {
            if let Ok(full) = read {
                this.take(full, cx);
            }
            match unsure(this) {
                true => Err(error),
                false => Ok(()),
            }
        })?
    }

    pub(super) fn reply_ended(
        &mut self,
        thread: &ForgeId,
        failed: Option<Error>,
        cx: &mut Context<Self>,
    ) {
        if let Some(reply) = self.reply_mut(thread) {
            reply.sending = false;
            reply.failed = failed;
            if let Some(thread) = self.known_thread(thread) {
                thread.comments.retain(|comment| comment.on_forge.is_some());
            }
        }
        cx.notify();
    }

    /// The threads of the replies that were to go out with the review, and couldn't be saved for it.
    pub(super) fn failed_replies(&self) -> impl Iterator<Item = &ForgeId> {
        let replies = self.replies.iter();
        let failed = replies.filter(|reply| reply.failed.is_some() && reply.in_review);
        failed.map(|reply| &reply.thread)
    }

    /// Has the replies that waited for the review show as sent, until they're read again.
    pub(super) fn replies_went(&mut self) {
        let KnownPullRequest::Read(full) = &mut self.known else {
            return;
        };
        let threads = Rc::make_mut(full).threads.iter_mut();
        let comments = threads.flat_map(|thread| &mut thread.comments);
        for on_forge in comments.filter_map(|comment| comment.on_forge.as_mut()) {
            on_forge.pending = false;
        }
    }

    /// Looks for the replies that may have arrived, and has `full` show those on their way. What
    /// was written since one was sent stays.
    pub(super) fn keep_replies(&mut self, full: &mut PullRequest) {
        self.replies.retain_mut(|reply| {
            let (maybe, thread) = (&mut reply.maybe, &reply.thread);
            let arrived = maybe.take_if(|attempt| attempt.is_in(full, thread));
            let Some(arrived) = arrived else {
                return true;
            };
            reply.failed = None;
            reply.outgoing() != arrived.text
        });
        for reply in self.replies.iter().filter(|reply| reply.sending) {
            reply.show_in(full);
        }
    }
}

#[cfg(test)]
mod tests;
