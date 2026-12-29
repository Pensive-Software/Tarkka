//! The person's review of the pull request: what's written of it so far, and sending it, which
//! never happens twice.

use std::{collections::HashSet, mem};

use anyhow::{Error, Result};
use gpui::{AsyncApp, Context, EventEmitter, WeakEntity};

use super::LivePullRequest;
use crate::{ForgeBackend, ForgeId, NewReview, PullRequest, UnsentSummary, Verdict, WriteProblem};

/// The review that's being written, which stays until it's sent or Tarkka quits.
#[derive(Default)]
pub struct DraftReview {
    pub written: NewReview,
    pub sending: bool,
    /// Why the last try failed.
    pub failed: Option<Error>,
    /// Set when GitHub didn't answer, until reading the pull request shows whether the review
    /// arrived.
    unanswered: Option<Attempt>,
}

impl DraftReview {
    /// Whether GitHub may have the review, although its answer never reached Tarkka. Sending the
    /// review again starts with reading the pull request, to see if the review is there.
    pub fn may_have_arrived(&self) -> bool {
        self.unanswered.is_some()
    }

    pub(super) fn unsent(&self) -> Option<UnsentSummary> {
        let text = self.outgoing().text;
        (!text.is_empty()).then(|| UnsentSummary {
            text,
            may_be_sent: self.sending || self.may_have_arrived(),
        })
    }

    fn outgoing(&self) -> NewReview {
        NewReview {
            verdict: self.written.verdict,
            text: self.written.text.trim().into(),
        }
    }
}

struct Attempt {
    review: NewReview,
    /// What had been said on the forge before.
    remarks: HashSet<ForgeId>,
    /// The comments and replies that were in the review.
    comments: HashSet<ForgeId>,
}

impl Attempt {
    fn is_in(&self, full: &PullRequest) -> bool {
        let NewReview { verdict, text } = &self.review;
        // Nothing but its comments shows that one was sent.
        if *verdict == Verdict::Commented && text.is_empty() {
            let comments = full.threads.iter().flat_map(|thread| &thread.comments);
            let sent = comments.filter_map(|comment| comment.on_forge.as_ref());
            let mut sent = sent.filter(|on_forge| !on_forge.pending);
            return sent.any(|on_forge| self.comments.contains(&on_forge.id));
        }
        full.remarks.iter().any(|remark| {
            let is_new = !self.remarks.contains(&remark.id) && full.me == remark.author;
            is_new && remark.verdict == Some(*verdict) && remark.text.trim() == text
        })
    }
}

/// The person's review went out, whichever page it was sent from.
pub struct ReviewSent;

impl EventEmitter<ReviewSent> for LivePullRequest {}

impl LivePullRequest {
    pub fn review(&self) -> &DraftReview {
        &self.review
    }

    pub fn write_review(&mut self, write: impl FnOnce(&mut NewReview), cx: &mut Context<Self>) {
        write(&mut self.review.written);
        cx.notify();
    }

    /// Whether the forge takes no verdict on this one, since it's the person's own.
    pub fn takes_only_comments(&self) -> bool {
        let full = self.known.full();
        let own = full.is_some_and(|full| full.pull.author == full.me);
        own && !self.backend.known(ForgeBackend::takes_own_verdict)
    }

    /// Whether the review has to say something first, or have a comment to go with it.
    pub fn review_needs_words(&self) -> bool {
        self.is_nothing(&self.review.outgoing())
    }

    /// How many comments and replies couldn't be saved or deleted on GitHub. The review can't be
    /// sent until they are, since it goes out with whatever GitHub has.
    pub fn failed_comments(&self) -> usize {
        let comments = self.pending().filter(|it| it.failed.is_some());
        comments.count() + self.failed_replies()
    }

    /// The part of [`Self::failed_comments`] that's replies.
    pub fn failed_replies(&self) -> usize {
        self.failed_review_replies().count() + self.failed_deletions().count()
    }

    fn is_nothing(&self, review: &NewReview) -> bool {
        let empty = review.text.is_empty() && self.waiting() == 0;
        empty && !(self.backend).known(|forge| forge.takes_empty(review.verdict))
    }

    fn can_send(&self, review: &NewReview) -> bool {
        self.failed_comments() == 0 && !self.is_nothing(review)
    }

    /// Tries again to save or delete what [`Self::failed_comments`] counts.
    pub fn try_failed_again(&mut self, cx: &mut Context<Self>) {
        let failed = self.pending.iter_mut().filter_map(|comment| {
            comment.deleted = comment.failed.as_ref()?.deleting;
            Some(comment.id)
        });
        for id in failed.collect::<Vec<_>>() {
            self.try_again(id, cx);
        }
        self.retry_failed_review_replies(cx);
        self.retry_failed_deletions(cx);
    }

    /// Sends the review with every comment, once those are saved. `commit` is the newest one the
    /// person has seen. Does nothing while something stands in its way.
    pub fn send_review(&mut self, commit: String, cx: &mut Context<Self>) {
        let review = self.review.outgoing();
        if self.review.sending || !self.can_send(&review) {
            return;
        }
        self.review.sending = true;
        self.review.failed = None;
        cx.notify();
        self.queue.push(
            async move |this, cx| {
                let tried = Self::try_sending(&this, review, commit, cx).await;
                this.update(cx, |this, cx| {
                    this.review.sending = false;
                    this.review.failed = tried.err();
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
    }

    async fn try_sending(
        this: &WeakEntity<Self>,
        review: NewReview,
        commit: String,
        cx: &mut AsyncApp,
    ) -> Result<()> {
        if this.read_with(cx, |this, _| this.review.may_have_arrived())? {
            let read = this.update(cx, |this, cx| this.call_read(cx))?.await?;
            let arrived = this.update(cx, |this, cx| {
                this.take(read, cx);
                this.review.unanswered.take().is_none()
            })?;
            if arrived {
                return Ok(());
            }
        }
        let sending = this.update(cx, |this, cx| {
            // One may have failed since, or be gone.
            (this.can_send(&review)).then(|| this.call_send(review, commit, cx))
        })?;
        let Some((attempt, sending)) = sending else {
            return Ok(());
        };
        let sent = sending.await;
        let unsure = match &sent {
            Ok(()) => false,
            Err(error) if error.downcast_ref() == Some(&WriteProblem::Unanswered) => true,
            Err(_) => return sent,
        };
        let read = this.update(cx, |this, cx| {
            this.review.unanswered = Some(attempt);
            this.call_read(cx)
        })?;
        let read = read.await;
        this.update(cx, |this, cx| {
            match read {
                Ok(full) => this.take(full, cx),
                // The review was sent, but the pull request couldn't be read afterwards. The next
                // read brings the review's comments back as threads.
                Err(_) if !unsure => {
                    this.mark_replies_sent();
                    this.pending.retain_mut(|comment| {
                        let went = comment.is_saved() || comment.deleted;
                        comment.there = None;
                        !went
                    });
                }
                Err(_) => {}
            }
            match this.review.unanswered.take_if(|_| !unsure) {
                Some(attempt) => this.review_sent(&attempt.review, cx),
                None if this.review.may_have_arrived() => return sent,
                None => {}
            }
            Ok(())
        })?
    }

    fn call_send(
        &self,
        review: NewReview,
        commit: String,
        cx: &mut Context<Self>,
    ) -> (Attempt, gpui::Task<Result<()>>) {
        let known = self.known.full().into_iter();
        let there = self.pending.iter().filter_map(|it| it.there.as_ref());
        let attempt = Attempt {
            review: review.clone(),
            remarks: known
                .flat_map(|full| &full.remarks)
                .map(|remark| remark.id.clone())
                .collect(),
            comments: (there.map(|there| &there.id))
                .chain(self.waiting_replies().map(|reply| &reply.id))
                .cloned()
                .collect(),
        };
        let pull = self.known.pull().id.clone();
        let send =
            move |forge: &(dyn ForgeBackend + 'static)| forge.send_review(&pull, &commit, &review);
        let sending = self.call("Couldn't send your review", send, cx);
        (attempt, sending)
    }

    /// Call it with everything that's read, before the rest takes it in.
    pub(super) fn find_review(&mut self, full: &PullRequest, cx: &mut Context<Self>) {
        let unanswered = &mut self.review.unanswered;
        if let Some(attempt) = unanswered.take_if(|attempt| attempt.is_in(full)) {
            self.review_sent(&attempt.review, cx);
        }
    }

    /// What was written since `review` was sent stays.
    fn review_sent(&mut self, review: &NewReview, cx: &mut Context<Self>) {
        if self.review.outgoing() == *review {
            mem::take(&mut self.review.written);
        }
        self.review.failed = None;
        cx.emit(ReviewSent);
        cx.notify();
    }
}
