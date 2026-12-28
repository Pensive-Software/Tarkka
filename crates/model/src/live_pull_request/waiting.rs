//! The replies that GitHub has saved in the person's unsent review, which they can still change or
//! delete.
//!
//! Such a reply is a [`PendingComment`], like every other comment in the review, so the same code
//! saves both, deletes them and tries again. Only where they show differs: a reply is in the thread
//! it answers.

use std::collections::HashSet;

use gpui::Context;

use super::{
    DraftReply, EarlierTextArrived, KnownPullRequest, LivePullRequest, PendingComment, PendingId,
    pending::There, thread_of,
};
use crate::{ForgeId, PullRequest, ReviewComment, ReviewThread, UnsentComment};

/// What the person is changing about a reply that's in their review.
pub(super) struct Edit {
    reply: PendingId,
    on_forge: Option<ForgeId>,
    old_text: String,
}

impl Edit {
    pub fn changes_to(&self, text: &str) -> bool {
        text != self.old_text
    }
}

impl PendingComment {
    /// The id that the reply has in its thread. GitHub gives it one when it's saved. Until then it's
    /// made up, so that the page can still tell which reply is meant.
    pub fn id_in_thread(&self) -> ForgeId {
        match &self.there {
            Some(there) => there.id.clone(),
            None => ForgeId(format!("unsaved-{}", self.id.0)),
        }
    }

    fn in_thread(&self) -> Option<ReviewComment> {
        let mut reply = self.unsent.thread.comments.first()?.clone();
        if let Some(on_forge) = &mut reply.on_forge {
            on_forge.id = self.id_in_thread();
        }
        Some(reply)
    }

    /// Adds this reply to the thread it answers, as `said`. The comments of a thread go from old to
    /// new.
    fn show_in(&self, full: &mut PullRequest, said: ReviewComment) {
        let thread = self.unsent.answers.as_ref();
        let Some(thread) = thread.and_then(|thread| thread_of(full, thread)) else {
            return;
        };
        let at = |comment: &ReviewComment| comment.on_forge.as_ref().map(|it| it.at);
        let mut comments = thread.comments.iter();
        let later = comments.position(|comment| at(comment) > at(&said));
        let position = later.unwrap_or(thread.comments.len());
        thread.comments.insert(position, said);
    }
}

/// Makes a comment of the review out of `said`, a reply that GitHub has in `thread`.
fn as_unsent(
    thread: &ReviewThread,
    answers: ForgeId,
    said: ReviewComment,
) -> Option<(There, UnsentComment)> {
    let there = There::of_reply(&thread.path, &said)?;
    let unsent = UnsentComment {
        thread: ReviewThread::local(thread.path.clone(), thread.place.clone(), vec![said]),
        answers: Some(answers),
        code: None,
        included: true,
        changes: None,
    };
    Some((there, unsent))
}

pub(super) fn waiting_replies_in(full: &PullRequest) -> Vec<(There, UnsentComment)> {
    let in_thread = |thread: &ReviewThread| {
        let answers = thread.on_forge.as_ref()?.id.clone();
        let comments = thread.comments.iter();
        let waiting = comments.filter(|it| it.on_forge.as_ref().is_some_and(|it| it.pending));
        let waiting = waiting.filter_map(|it| as_unsent(thread, answers.clone(), it.clone()));
        Some(waiting.collect::<Vec<_>>())
    };
    full.threads
        .iter()
        .filter_map(in_thread)
        .flatten()
        .collect()
}

impl LivePullRequest {
    /// The replies in the person's review, without those that are being deleted.
    pub fn waiting_replies(&self) -> impl Iterator<Item = &PendingComment> {
        self.in_review()
            .filter(|comment| comment.unsent.answers.is_some())
    }

    /// `id` is the one that the reply has in its thread.
    pub fn waiting_reply(&self, id: &ForgeId) -> Option<&PendingComment> {
        self.waiting_replies().find(|it| it.id_in_thread() == *id)
    }

    /// Whether a reply that the person deleted is in its thread after all, because GitHub couldn't
    /// delete it or the review was sent first. `on_forge` is the id it had in the thread.
    pub fn is_reply_back(&self, id: PendingId, on_forge: &ForgeId) -> bool {
        let full = self.known.full().into_iter();
        let comments = full
            .flat_map(|full| &full.threads)
            .flat_map(|it| &it.comments);
        let mut known = comments.filter_map(|comment| comment.on_forge.as_ref());
        known.any(|comment| comment.id == *on_forge) || self.waiting_replies().any(|it| it.id == id)
    }

    /// The draft in which the person is changing a reply of their review.
    pub(super) fn edit_of(&self, id: PendingId) -> Option<&DraftReply> {
        let edits = |draft: &&DraftReply| draft.edit.as_ref().is_some_and(|it| it.reply == id);
        self.replies.iter().find(edits)
    }

    /// Moves a reply from its thread to the box where replies to that thread are written. Does
    /// nothing if the person is already writing one there. [`Self::send_reply`] saves what they
    /// change.
    pub fn edit_waiting_reply(&mut self, id: PendingId, cx: &mut Context<Self>) {
        let Some(reply) = self.waiting_replies().find(|reply| reply.id == id) else {
            return;
        };
        let (Some(thread), text) = (reply.unsent.answers.clone(), reply.here().text) else {
            return;
        };
        let edit = Edit {
            reply: id,
            on_forge: reply.there.as_ref().map(|there| there.id.clone()),
            old_text: text.clone(),
        };
        if self.reply_to(&thread).is_none() {
            self.write_reply(&thread, text, cx);
            if let Some(draft) = self.reply_mut(&thread) {
                draft.edit = Some(edit);
            }
            self.show_own_replies();
        }
    }

    /// Saves what the person changed about a reply of their review. Returns `false` when what they
    /// wrote is a new reply instead, which still has to be sent.
    pub(super) fn save_edit(&mut self, thread: &ForgeId, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.reply_to(thread) else {
            return false;
        };
        let (Some(edit), text) = (&draft.edit, draft.outgoing().to_string()) else {
            return false;
        };
        let (id, changed) = (edit.reply, edit.changes_to(&text));
        if text.is_empty() {
            return true;
        }
        self.replies.retain(|draft| draft.thread != *thread);
        let reply = self.find(id).filter(|_| changed);
        let reply = reply.and_then(|reply| reply.unsent.thread.comments.first_mut());
        if let Some(reply) = reply {
            reply.text = text;
            self.try_again(id, cx);
        }
        self.show_own_replies();
        cx.notify();
        true
    }

    /// Ends the edits of replies that are no longer in the review. The review was sent, or the reply
    /// was deleted on GitHub. What the person changed about such a reply becomes a new reply, which
    /// isn't sent until they say so.
    fn end_edits(&mut self, full: &PullRequest) {
        let comments = full.threads.iter().flat_map(|thread| &thread.comments);
        let sent = comments.filter_map(|comment| comment.on_forge.as_ref());
        let sent: HashSet<_> = sent.filter(|it| !it.pending).map(|it| &it.id).collect();
        let in_review: Vec<_> = self.pending.iter().map(|reply| reply.id).collect();
        self.replies.retain_mut(|draft| {
            let gone = |edit: &mut Edit| !in_review.contains(&edit.reply);
            let Some(edit) = draft.edit.take_if(gone) else {
                return true;
            };
            if (edit.on_forge.as_ref()).is_some_and(|id| sent.contains(id)) {
                draft.failed = Some(EarlierTextArrived.into());
            }
            edit.changes_to(draft.outgoing())
        });
    }

    /// Keeps the text of replies that couldn't be saved before GitHub deleted their thread. They
    /// can't show anywhere, and would otherwise keep the review from being sent.
    pub(super) fn take_replies_without_a_thread(&mut self, full: &mut PullRequest) {
        let lost = self.pending.extract_if(.., |reply| {
            let thread = reply.unsent.answers.as_ref();
            thread.is_some_and(|thread| thread_of(full, thread).is_none())
        });
        let lost = lost.filter(|reply| !reply.deleted);
        let drafts = lost.filter_map(|reply| DraftReply::of_unsaved(reply.unsent));
        self.replies.extend(drafts);
    }

    /// GitHub has a reply that the person sent. It's in their review if they have one that isn't
    /// sent, and otherwise everyone can see it.
    pub(super) fn reply_arrived(&mut self, thread: &ForgeId, reply: ReviewComment) {
        let commit = self.head().to_string();
        if let Some(known) = self.known_thread(thread) {
            let in_review = (reply.on_forge.as_ref()).is_some_and(|on_forge| on_forge.pending);
            if !in_review {
                known.comments.push(reply);
            } else if let Some((there, unsent)) = as_unsent(known, thread.clone(), reply) {
                self.add(unsent, commit, Some(there));
            }
        }
        self.show_own_replies();
    }

    /// Puts the person's own replies in the threads of `full` as they are here: with the text they
    /// changed, without the ones they deleted or are changing, and with the one that's being sent.
    pub(super) fn put_own_replies_in(&self, full: &mut PullRequest) {
        for thread in &mut full.threads {
            let is_sent = |comment: &ReviewComment| {
                (comment.on_forge.as_ref()).is_some_and(|on_forge| !on_forge.pending)
            };
            thread.comments.retain(is_sent);
        }
        let edited = |id| self.edit_of(id).is_some();
        for reply in self.waiting_replies().filter(|reply| !edited(reply.id)) {
            if let Some(said) = reply.in_thread() {
                reply.show_in(full, said);
            }
        }
        for draft in self.replies.iter().filter(|draft| draft.sending) {
            draft.show_in(full);
        }
    }

    /// Call it after a change to the person's own replies.
    pub(super) fn show_own_replies(&mut self) {
        if let Some(full) = self.known.full().cloned() {
            self.show((*full).clone());
        }
    }

    /// Shows `full` together with the person's own replies.
    pub(super) fn show(&mut self, mut full: PullRequest) {
        self.end_edits(&full);
        self.put_own_replies_in(&mut full);
        if self.known.full().is_none_or(|known| **known != full) {
            self.known = KnownPullRequest::Read(full.into());
        }
    }

    /// Call it when the review was sent but the pull request couldn't be read again. Until the next
    /// read, this shows the review's replies as GitHub had them when the review was sent.
    pub(super) fn mark_replies_sent(&mut self) {
        let Some(full) = self.known.full() else {
            return;
        };
        let mut full = (**full).clone();
        for reply in &self.pending {
            let (Some(there), Some(mut said)) = (&reply.there, reply.in_thread()) else {
                continue;
            };
            said.text.clone_from(&there.said.text);
            if let Some(on_forge) = &mut said.on_forge {
                on_forge.pending = false;
            }
            reply.show_in(&mut full, said);
        }
        self.known = KnownPullRequest::Read(full.into());
    }
}

#[cfg(test)]
mod tests;
