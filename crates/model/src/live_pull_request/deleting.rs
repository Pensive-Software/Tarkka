//! Deleting a reply that waits in the person's unsent review.
//!
//! The reply leaves its thread at once. If GitHub can't delete it, the reply is put back, and the
//! review can't be sent until the person tries again or changes the reply instead.

use anyhow::{Error, Result};
use gpui::Context;

use super::{DraftReply, LivePullRequest, thread_of};
use crate::{ForgeId, PullRequest, ReviewComment, ReviewThread};

/// A reply that GitHub was asked to delete.
pub(super) struct Deletion {
    thread: ForgeId,
    pub(super) id: ForgeId,
    reply: ReviewComment,
    /// Where the reply was among the comments of its thread.
    position: usize,
    /// Why GitHub couldn't delete the reply, which is back in its thread.
    pub(super) failed: Option<Error>,
}

/// Where the comment `id` is in `thread`, and whether it's in the person's unsent review.
pub(super) fn find(thread: &ReviewThread, id: &ForgeId) -> Option<(usize, bool)> {
    let mut comments = thread.comments.iter().enumerate();
    comments.find_map(|(position, comment)| {
        let on_forge = comment.on_forge.as_ref().filter(|it| it.id == *id)?;
        Some((position, on_forge.pending))
    })
}

impl LivePullRequest {
    /// Deletes a reply that's in the person's review. To undo that, give the returned draft to
    /// [`Self::undo_deleting_reply`].
    pub fn delete_reply(
        &mut self,
        thread: &ForgeId,
        id: &ForgeId,
        cx: &mut Context<Self>,
    ) -> Option<DraftReply> {
        let mut draft = self.change_reply(thread, id)?;
        draft.changes.as_mut()?.text.clear();
        let known = self.known_thread(thread)?;
        let (position, _) = find(known, id)?;
        let reply = known.comments.remove(position);
        self.deletions.retain(|deletion| deletion.id != *id);
        self.deletions.push(Deletion {
            thread: thread.clone(),
            id: id.clone(),
            reply,
            position,
            failed: None,
        });
        cx.notify();
        let id = id.clone();
        self.queue.push(
            async move |this, cx| {
                let reply = id.clone();
                let deleting = this.update(cx, |this, cx| {
                    // The reply isn't deleted if the person pressed Undo since, or if the review
                    // was sent.
                    let still = this.deletions.iter().any(|it| it.id == id);
                    let delete = "Couldn't delete your reply";
                    still.then(|| this.call(delete, move |it| it.delete_comment(&reply), cx))
                });
                if let Ok(Some(deleting)) = deleting {
                    let answer = deleting.await;
                    this.update(cx, |this, cx| this.deletion_answered(&id, answer, cx))
                        .ok();
                }
            },
            cx,
        );
        Some(draft)
    }

    pub(super) fn deletion_answered(
        &mut self,
        id: &ForgeId,
        answer: Result<()>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.deletions.iter().position(|it| it.id == *id) else {
            return;
        };
        let mut deletion = self.deletions.remove(at);
        if let Err(error) = answer {
            self.show_again(&deletion);
            deletion.failed = Some(error);
            self.deletions.push(deletion);
        }
        cx.notify();
    }

    fn show_again(&mut self, deletion: &Deletion) {
        if let Some(thread) = self.known_thread(&deletion.thread) {
            let position = deletion.position.min(thread.comments.len());
            thread.comments.insert(position, deletion.reply.clone());
        }
    }

    /// Does nothing if GitHub deleted the reply already.
    pub(super) fn stop_deleting(&mut self, id: &ForgeId) {
        if let Some(at) = self.deletions.iter().position(|it| it.id == *id) {
            let deletion = self.deletions.remove(at);
            if deletion.failed.is_none() {
                self.show_again(&deletion);
            }
        }
    }

    /// Puts a deleted reply back in the person's review, even if nothing else is in it any more.
    /// Does nothing if the person has started another reply to the same thread.
    pub fn undo_deleting_reply(&mut self, reply: DraftReply, cx: &mut Context<Self>) {
        let thread = reply.thread.clone();
        if self.reply_to(&thread).is_none() {
            self.put_reply_back(reply, cx);
            self.send_reply(&thread, cx);
        }
    }

    /// Keeps the replies that are being deleted out of `full`, which was just read from GitHub. A
    /// reply whose review was sent meanwhile stays, since everyone can see it by now.
    pub(super) fn keep_deleting(&mut self, full: &mut PullRequest) {
        self.deletions.retain(|deletion| {
            let Some(thread) = thread_of(full, &deletion.thread) else {
                return false;
            };
            let Some((position, in_review)) = find(thread, &deletion.id) else {
                return false;
            };
            if in_review && deletion.failed.is_none() {
                thread.comments.remove(position);
            }
            in_review
        });
    }

    /// Why a reply in `thread` couldn't be deleted.
    pub fn not_deleted(&self, thread: &ForgeId) -> Option<&Error> {
        let mut failed = self.failed_deletions();
        failed.find(|it| it.thread == *thread)?.failed.as_ref()
    }

    pub(super) fn failed_deletions(&self) -> impl Iterator<Item = &Deletion> {
        self.deletions.iter().filter(|it| it.failed.is_some())
    }

    pub(super) fn retry_failed_deletions(&mut self, cx: &mut Context<Self>) {
        let failed = self.failed_deletions();
        let failed = failed.map(|deletion| (deletion.thread.clone(), deletion.id.clone()));
        for (thread, id) in failed.collect::<Vec<_>>() {
            self.delete_reply(&thread, &id, cx);
        }
    }

    /// Whether the reply that `draft` changes is in its thread.
    pub fn is_in_thread(&self, draft: &DraftReply) -> bool {
        let mut threads = self.known.full().into_iter().flat_map(|full| &full.threads);
        (draft.changes()).is_some_and(|id| threads.any(|thread| find(thread, id).is_some()))
    }
}

#[cfg(test)]
mod tests;
