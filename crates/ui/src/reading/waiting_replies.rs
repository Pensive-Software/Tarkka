//! The buttons to change or delete a reply that waits in the person's unsent review.

use components::Said;
use gpui::{Context, Window};
use model::{DraftReply, ForgeId};

use super::{
    ReadingView,
    comments::{Comment, CommentId, Status},
    dropped::What,
};
use crate::view_callback;

impl ReadingView {
    /// Adds the buttons to what `comment` says. `said` has one entry for each comment of the thread.
    pub(super) fn offer_changes(
        &self,
        comment: &Comment,
        said: impl IntoIterator<Item = Said>,
        cx: &Context<Self>,
    ) -> Vec<Said> {
        let thread = comment.id;
        let changing = self
            .thread_on_forge(thread)
            .and_then(|(forge, on_forge)| forge.read(cx).reply_to(&on_forge)?.changes().cloned());
        // While a reply is being sent, the thread has no reply box to put another one in.
        let offers = comment.status == Status::OnForge && !comment.is_sending_reply();
        let comments = comment.thread.comments.iter().zip(said);
        let said = comments.map(|(reply, said)| {
            let on_forge = reply.on_forge.as_ref();
            let Some(waiting) =
                on_forge.filter(|it| offers && it.pending && changing.as_ref() != Some(&it.id))
            else {
                return said;
            };
            let (edited, deleted) = (waiting.id.clone(), waiting.id.clone());
            said.on_edit(view_callback(cx, move |this: &mut Self, window, cx| {
                this.edit_reply(thread, &edited, window, cx)
            }))
            .on_delete(view_callback(cx, move |this: &mut Self, _, cx| {
                this.delete_reply(thread, &deleted, cx)
            }))
        });
        said.collect()
    }

    /// Opens the thread's reply box with the text of the reply.
    pub(super) fn edit_reply(
        &mut self,
        thread: CommentId,
        reply: &ForgeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((forge, on_forge)) = self.thread_on_forge(thread) else {
            return;
        };
        let draft = forge.update(cx, |forge, _| forge.change_reply(&on_forge, reply));
        if let Some(draft) = draft {
            self.write_reply_again(thread, draft, window, cx);
        }
    }

    pub(super) fn delete_reply(
        &mut self,
        thread: CommentId,
        reply: &ForgeId,
        cx: &mut Context<Self>,
    ) {
        let Some((forge, on_forge)) = self.thread_on_forge(thread) else {
            return;
        };
        let place = self.comments.get(thread).map(|it| self.place_in_words(it));
        let deleted = forge.update(cx, |forge, cx| forge.delete_reply(&on_forge, reply, cx));
        if let Some((reply, place)) = deleted.zip(place) {
            let reply = Box::new(reply);
            self.offer_back_noting(What::DeletedReply { thread, reply }, place, cx);
        }
    }

    pub(super) fn undo_deleting_reply(
        &mut self,
        thread: CommentId,
        reply: DraftReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // If the box already has a reply, that reply goes to a toast with its own Undo.
        self.cancel_reply(thread, window, cx);
        if let Some(pull_request) = &self.pull_request {
            (pull_request.forge).update(cx, |forge, cx| forge.undo_deleting_reply(reply, cx));
        }
    }
}

#[cfg(test)]
mod tests;
