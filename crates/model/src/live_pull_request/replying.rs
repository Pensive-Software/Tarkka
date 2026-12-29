//! Replying to the threads of a pull request.
//!
//! The hard part is never sending the same reply twice. Sometimes GitHub gets a reply, but the
//! connection drops before GitHub's answer reaches Tarkka. Tarkka then can't tell whether the reply
//! arrived, so it finds out by reading the thread:
//!
//! 1. Just before sending a reply, Tarkka notes its text and which comments the thread already has.
//!    That's an [`Attempt`].
//! 2. If no answer comes, Tarkka reads the thread. A new comment from the same person with the same
//!    text means the reply arrived.
//! 3. If the reply isn't there, or the thread can't be read either, the person is told that their
//!    reply may not be sent. When they send it again, Tarkka reads the thread first, and only sends
//!    the reply if it still isn't there.
//! 4. The person may have changed the text before sending it again. If the earlier text did arrive,
//!    Tarkka doesn't send the new text as a second reply. The thread now shows the earlier text, so
//!    the person can decide what to do with the new one. That's [`EarlierTextArrived`].
//!
//! A draft can also change a reply that waits in the person's unsent review. Until the person sends
//! the draft, the reply stays as it is on GitHub. If the reply was deleted, the draft becomes a new
//! reply in the review. If the review was sent, everyone can see the reply, so the draft doesn't
//! change it any more. That's [`EarlierTextArrived`] too.

use std::{collections::HashSet, fmt, mem, rc::Rc};

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, WeakEntity};

use super::{KnownPullRequest, LivePullRequest, deleting::find, thread_of};
use crate::{
    CommentOnForge, ForgeId, PullRequest, ReviewComment, ReviewThread, UnsentComment, WriteProblem,
};

/// The reply wasn't sent, because GitHub already has it with the text from before the person changed
/// it.
#[derive(Debug)]
pub struct EarlierTextArrived;

impl fmt::Display for EarlierTextArrived {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this reply already arrived with its earlier text")
    }
}

impl std::error::Error for EarlierTextArrived {}

/// A reply the person is writing or sending. It's kept until GitHub has it, they discard it, or
/// Tarkka quits.
pub struct DraftReply {
    pub thread: ForgeId,
    pub text: String,
    /// While this is true, the thread already shows the reply.
    pub sending: bool,
    /// Why the reply couldn't be sent.
    pub failed: Option<Error>,
    /// Whether the reply belongs in the person's unsent review. If the reply couldn't be saved there,
    /// the review can't be sent yet, or it would go out without the reply.
    for_review: bool,
    /// The thread's file and lines, without its comments. If the thread is deleted on GitHub, the
    /// reply can still be listed with the place it was about.
    empty_thread: ReviewThread,
    /// Set when GitHub didn't answer, until reading the thread shows whether the reply arrived.
    unanswered: Option<Attempt>,
    pub(super) changes: Option<Change>,
    /// While this draft is being sent, the thread shows the draft's text in place of the reply that
    /// the draft changes. That reply is kept here.
    covers: Option<ReviewComment>,
}

/// A reply in the person's unsent review that a [`DraftReply`] changes.
pub(super) struct Change {
    id: ForgeId,
    /// What the reply says on GitHub. Empty if the reply was deleted there.
    pub(super) text: String,
}

/// What's needed to recognize a reply in its thread later.
struct Attempt {
    text: String,
    comments_before: HashSet<ForgeId>,
}

impl Attempt {
    fn has_arrived_in(&self, full: &mut PullRequest, thread: &ForgeId) -> bool {
        let me = full.me.clone();
        let said = thread_of(full, thread).into_iter();
        said.flat_map(|thread| &thread.comments).any(|comment| {
            let on_forge = comment.on_forge.as_ref();
            let is_new = on_forge.is_some_and(|it| !self.comments_before.contains(&it.id));
            is_new && me == comment.author && comment.text.trim() == self.text
        })
    }
}

impl DraftReply {
    fn new(thread: &ReviewThread, id: ForgeId, text: String) -> Self {
        Self {
            thread: id,
            text,
            sending: false,
            failed: None,
            for_review: false,
            empty_thread: ReviewThread::local(
                thread.path.clone(),
                thread.place.clone(),
                Vec::new(),
            ),
            unanswered: None,
            changes: None,
            covers: None,
        }
    }

    /// The reply in the person's review that this draft changes.
    pub fn changes(&self) -> Option<&ForgeId> {
        self.changes.as_ref().map(|change| &change.id)
    }

    /// Whether anything would be lost with this draft.
    pub fn says_something_new(&self) -> bool {
        let known = (self.changes.as_ref()).map_or("", |change| change.text.trim());
        !self.outgoing().is_empty() && self.outgoing() != known
    }

    /// Whether GitHub may have the reply, although its answer never reached Tarkka.
    pub fn may_have_arrived(&self) -> bool {
        self.unanswered.is_some()
    }

    fn outgoing(&self) -> &str {
        self.text.trim()
    }

    fn show_in(&mut self, full: &mut PullRequest) {
        let said = ReviewComment::local(full.me.to_string(), self.outgoing());
        let Some(thread) = thread_of(full, &self.thread) else {
            return;
        };
        let changed = self.changes().and_then(|id| find(thread, id));
        self.covers = match changed {
            Some((position, _)) => Some(mem::replace(&mut thread.comments[position], said)),
            None => {
                thread.comments.push(said);
                None
            }
        };
    }

    pub(super) fn unsent(&self, author: &str) -> Option<UnsentComment> {
        let said = ReviewComment::local(author, self.outgoing());
        self.says_something_new().then(|| UnsentComment {
            thread: ReviewThread {
                comments: vec![said],
                ..self.empty_thread.clone()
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

    /// Whether a new reply becomes part of the person's review instead of being sent right away.
    ///
    /// This is GitHub's rule. While someone has an unsent review of a pull request, GitHub puts
    /// each reply they write there into that review, and nobody else sees it until they send the
    /// review. If the review is already being sent, a new reply is sent after it, on its own.
    pub fn replies_join_review(&self) -> bool {
        !self.review.sending && self.waiting() > 0
    }

    /// Whether the reply that the person is writing in `thread` becomes part of their review.
    pub fn joins_review(&self, thread: &ForgeId) -> bool {
        let reply = self.reply_to(thread);
        self.replies_join_review() || reply.is_some_and(|reply| reply.changes.is_some())
    }

    /// The thread in which the person is changing a reply that waits in their review. If the review
    /// were sent now, it would have the reply as it was.
    pub fn thread_with_change(&self) -> Option<&ForgeId> {
        let mut replies = self.replies.iter();
        let reply =
            replies.find(|it| it.changes.is_some() && !it.sending && it.failed.is_none())?;
        Some(&reply.thread)
    }

    /// The replies GitHub has saved in the person's unsent review.
    pub(super) fn waiting_replies(&self) -> impl Iterator<Item = &CommentOnForge> {
        let full = self.known.full().into_iter();
        let comments = full.flat_map(|full| &full.threads);
        let comments = comments.flat_map(|thread| &thread.comments);
        let covered = self.replies.iter().filter_map(|it| it.covers.as_ref());
        let comments = comments.chain(covered);
        let on_forge = comments.filter_map(|comment| comment.on_forge.as_ref());
        on_forge.filter(|comment| comment.pending)
    }

    /// Sets the text of the person's reply to `thread`, and starts the reply if there's none yet.
    pub fn write_reply(&mut self, thread: &ForgeId, text: String, cx: &mut Context<Self>) {
        if let Some(reply) = self.reply_mut(thread) {
            reply.text = text;
        } else if let Some(known) = self.known_thread(thread) {
            let reply = DraftReply::new(known, thread.clone(), text);
            self.replies.push(reply);
        }
        cx.notify();
    }

    /// Discards the person's reply to `thread`. To undo that, give the returned reply to
    /// [`Self::put_reply_back`].
    pub fn take_reply(&mut self, thread: &ForgeId, cx: &mut Context<Self>) -> Option<DraftReply> {
        let at = self.replies.iter().position(|it| it.thread == *thread)?;
        cx.notify();
        Some(self.replies.remove(at))
    }

    /// A draft to change a reply that's in the person's review. It starts with what the reply says.
    /// Give it to [`Self::put_reply_back`] to have the person write in it.
    pub fn change_reply(&mut self, thread: &ForgeId, id: &ForgeId) -> Option<DraftReply> {
        let known = self.known_thread(thread)?;
        let (position, _) = find(known, id).filter(|(_, in_review)| *in_review)?;
        let text = known.comments[position].text.clone();
        let mut draft = DraftReply::new(known, thread.clone(), text.clone());
        draft.changes = Some(Change {
            id: id.clone(),
            text,
        });
        Some(draft)
    }

    /// Does nothing if the person has started another reply to the same thread.
    pub fn put_reply_back(&mut self, reply: DraftReply, cx: &mut Context<Self>) {
        if self.reply_to(&reply.thread).is_none() {
            if let Some(id) = reply.changes() {
                self.stop_deleting(id);
            }
            self.replies.push(reply);
            cx.notify();
        }
    }

    pub fn send_reply(&mut self, thread: &ForgeId, cx: &mut Context<Self>) {
        self.send_reply_in(thread, self.joins_review(thread), cx);
    }

    pub(super) fn retry_failed_review_replies(&mut self, cx: &mut Context<Self>) {
        for thread in self.failed_review_replies().cloned().collect::<Vec<_>>() {
            // The person may have deleted everything else in the review since. The reply was meant
            // for the review, so it still goes there.
            self.send_reply_in(&thread, true, cx);
        }
    }

    fn send_reply_in(&mut self, thread: &ForgeId, for_review: bool, cx: &mut Context<Self>) {
        let mut replies = self.replies.iter_mut();
        let Some(reply) = replies.find(|reply| reply.thread == *thread) else {
            return;
        };
        if reply.sending || reply.outgoing().is_empty() {
            return;
        }
        reply.sending = true;
        reply.for_review = for_review;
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
        let may_have_arrived =
            |this: &Self| (this.reply_to(thread)).is_some_and(DraftReply::may_have_arrived);
        if this.read_with(cx, |this, _| may_have_arrived(this))? {
            let read = this.update(cx, |this, cx| this.call_read(cx))?.await?;
            let has_arrived = this.update(cx, |this, cx| {
                this.take(read, cx);
                let reply = this.reply_mut(thread);
                reply.is_none_or(|reply| reply.unanswered.take().is_none())
            })?;
            if has_arrived {
                // The reply arrived. It's only still here if its text was changed after it was sent.
                // A draft that changes a reply in the review then sends its new text as another
                // change.
                let left = this.read_with(cx, |this, _| {
                    (this.reply_to(thread)).map(|reply| reply.changes.is_some())
                })?;
                match left {
                    None => return Ok(()),
                    Some(false) => return Err(EarlierTextArrived.into()),
                    Some(true) => {}
                }
            }
        }
        let was_sent = this.update(cx, |this, _| {
            let reply = this.reply_mut(thread)?;
            let covered = reply.covers.as_ref()?.on_forge.as_ref()?;
            (!covered.pending).then(|| reply.changes = None)
        })?;
        if was_sent.is_some() {
            return Err(EarlierTextArrived.into());
        }
        let sending = this.update(cx, |this, cx| {
            let comments = this.known_thread(thread).into_iter();
            let comments = comments.flat_map(|thread| &thread.comments);
            let comments = comments.filter_map(|it| Some(it.on_forge.as_ref()?.id.clone()));
            let comments_before = comments.collect();
            let reply = this.reply_to(thread)?;
            let (text, for_review) = (reply.outgoing().to_string(), reply.for_review);
            let attempt = Attempt {
                text: text.clone(),
                comments_before,
            };
            let (pull, thread) = (this.known.pull().id.clone(), thread.clone());
            let changes = reply.changes().cloned();
            let call = this.call(
                "Couldn't send your reply",
                move |forge| {
                    if let Some(id) = changes {
                        let changed = forge.edit_comment(&id, &text);
                        let gone =
                            |error: &Error| error.downcast_ref() == Some(&WriteProblem::Gone);
                        if !changed.as_ref().is_err_and(gone) {
                            return changed;
                        }
                    }
                    forge.reply(&pull, &thread, &text, for_review)
                },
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
                    this.replace_sending(thread, Some(said));
                });
            }
            Err(error) => error,
        };
        if error.downcast_ref() != Some(&WriteProblem::Unanswered) {
            return Err(error);
        }
        let read = this.update(cx, |this, cx| {
            if let Some(reply) = this.reply_mut(thread) {
                reply.unanswered = Some(attempt);
            }
            this.call_read(cx)
        })?;
        let read = read.await;
        this.update(cx, |this, cx| {
            if let Ok(full) = read {
                this.take(full, cx);
            }
            match may_have_arrived(this) {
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
            let covered = reply.covers.take();
            self.replace_sending(thread, covered);
        }
        cx.notify();
    }

    /// Shows `said` in `thread` in place of the reply that was being sent.
    fn replace_sending(&mut self, thread: &ForgeId, said: Option<ReviewComment>) {
        if let Some(ReviewThread { comments, .. }) = self.known_thread(thread) {
            let sending = comments.iter().position(|it| it.on_forge.is_none());
            let start = sending.unwrap_or(comments.len());
            let end = sending.map_or(start, |at| at + 1);
            comments.splice(start..end, said);
        }
    }

    /// The threads whose replies are for the person's review, but couldn't be saved in it.
    pub(super) fn failed_review_replies(&self) -> impl Iterator<Item = &ForgeId> {
        let replies = self.replies.iter();
        let failed = replies.filter(|reply| reply.failed.is_some() && reply.for_review);
        failed.map(|reply| &reply.thread)
    }

    /// Call it when the review was sent but the pull request couldn't be read again. The review's
    /// replies would otherwise keep showing as not sent until the next read.
    pub(super) fn mark_replies_sent(&mut self) {
        let KnownPullRequest::Read(full) = &mut self.known else {
            return;
        };
        let threads = Rc::make_mut(full).threads.iter_mut();
        let comments = threads.flat_map(|thread| &mut thread.comments);
        let covered = self.replies.iter_mut().filter_map(|it| it.covers.as_mut());
        let comments = comments.chain(covered);
        for on_forge in comments.filter_map(|comment| comment.on_forge.as_mut()) {
            on_forge.pending = false;
        }
    }

    /// Matches the person's replies with `full`, which was just read from GitHub. A reply that turns
    /// out to have arrived is dropped, unless its text was changed after it was sent. Replies that are
    /// still being sent are added to `full`, so they stay in view.
    pub(super) fn match_replies(&mut self, full: &mut PullRequest) {
        self.replies.retain_mut(|reply| {
            let (unanswered, thread) = (&mut reply.unanswered, &reply.thread);
            let arrived = unanswered.take_if(|attempt| attempt.has_arrived_in(full, thread));
            let Some(arrived) = arrived else {
                return true;
            };
            reply.failed = None;
            reply.outgoing() != arrived.text
        });
        for reply in self.replies.iter_mut().filter(|reply| reply.sending) {
            reply.show_in(full);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
