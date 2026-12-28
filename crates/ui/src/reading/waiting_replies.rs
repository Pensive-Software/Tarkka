//! The buttons on a reply that's in the person's unsent review, to change it, delete it, or try
//! again when GitHub didn't do one of those.

use components::Said;
use gpui::{App, Context, SharedString, Window};
use model::{NotSaved, PendingComment, PendingId, UnsentComment, WriteProblem};

use super::{
    ReadingView,
    comments::{Comment, CommentId},
    dropped::What,
    saving::{Saving, why_not_done},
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
        let has_reply_box = self.has_reply_box(comment);
        let comments = comment.thread.comments.iter().zip(said);
        let said = comments.map(|(reply, said)| {
            let on_forge = reply.on_forge.as_ref().filter(|it| it.pending);
            let forge = self.reader.as_ref().map(|reader| reader.forge.read(cx));
            let waiting = on_forge.zip(forge);
            match waiting.and_then(|(on_forge, forge)| forge.waiting_reply(&on_forge.id)) {
                Some(reply) if reply.is_being_saved() => match comment.saving {
                    Saving::Slow => said.age("Saving"),
                    _ => said,
                },
                Some(reply) => Self::with_buttons(said, comment.id, reply, !has_reply_box, cx),
                None => said,
            }
        });
        said.collect()
    }

    fn with_buttons(
        said: Said,
        thread: CommentId,
        reply: &PendingComment,
        can_edit: bool,
        cx: &Context<Self>,
    ) -> Said {
        let id = reply.id;
        let is_gone =
            |failed: &NotSaved| matches!(failed.error.downcast_ref(), Some(WriteProblem::Gone));
        let mut said = said;
        if let Some(failed) = reply.failed.as_ref().filter(|failed| !is_gone(failed)) {
            let deleting = failed.deleting;
            said = said.on_retry(view_callback(cx, move |this: &mut Self, _, cx| {
                match (deleting, &this.reader) {
                    (true, _) => this.delete_reply(thread, id, cx),
                    (false, Some(reader)) => {
                        (reader.forge).update(cx, |forge, cx| forge.try_again(id, cx))
                    }
                    (false, None) => {}
                }
            }));
        }
        if can_edit {
            said = said.on_edit(view_callback(cx, move |this: &mut Self, window, cx| {
                this.edit_reply(thread, id, window, cx)
            }));
        }
        said.on_delete(view_callback(cx, move |this: &mut Self, _, cx| {
            this.delete_reply(thread, id, cx)
        }))
    }

    /// Why GitHub couldn't save or delete a reply in this thread.
    pub(super) fn waiting_reply_problem(
        &self,
        comment: &Comment,
        cx: &App,
    ) -> Option<SharedString> {
        let forge = self.reader.as_ref()?.forge.read(cx);
        let thread = &comment.thread.on_forge.as_ref()?.id;
        let mut replies = forge.waiting_replies();
        let failed = replies.find_map(|reply| {
            let failed = reply.failed.as_ref()?;
            (reply.unsent.answers.as_ref() == Some(thread)).then_some(failed)
        })?;
        let done = match failed.deleting {
            true => "deleted",
            false => "saved",
        };
        let repository = forge.repository();
        Some(why_not_done(&failed.error, done, failed.unsure, repository))
    }

    /// Moves the reply to the thread's reply box.
    pub(super) fn edit_reply(
        &mut self,
        thread: CommentId,
        reply: PendingId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(reader) = &self.reader {
            (reader.forge).update(cx, |forge, cx| forge.edit_waiting_reply(reply, cx));
        }
        // Scrolling to the box goes by the height of the thread, which is lower without the reply.
        self.show_newer(cx);
        self.start_reply(thread, window, cx);
    }

    /// The thread whose reply box has a reply from the review that the person is changing.
    pub(super) fn edited_reply(&self, cx: &App) -> Option<CommentId> {
        let mut replies = self.reader.as_ref()?.forge.read(cx).replies().iter();
        let edit = replies.find(|reply| reply.is_edit())?;
        Some(self.comments.on_forge(&edit.thread)?.id)
    }

    pub(super) fn delete_reply(
        &mut self,
        thread: CommentId,
        id: PendingId,
        cx: &mut Context<Self>,
    ) {
        let Some(forge) = self.reader.as_ref().map(|reader| reader.forge.clone()) else {
            return;
        };
        let unsent = {
            let mut replies = forge.read(cx).waiting_replies();
            let reply = replies.find(|reply| reply.id == id);
            reply.map(|reply| (reply.id_in_thread(), reply.unsent.clone()))
        };
        let place = self.comments.get(thread).map(|it| self.place_in_words(it));
        if let Some(((on_forge, unsent), place)) = unsent.zip(place) {
            let what = What::DeletedReply {
                thread,
                id,
                on_forge,
                unsent: Box::new(unsent),
            };
            self.offer_back_noting(what, place, cx);
            forge.update(cx, |forge, cx| forge.delete(id, cx));
        }
    }

    pub(super) fn undo_delete_reply(
        &mut self,
        thread: CommentId,
        id: PendingId,
        unsent: UnsentComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(reader) = &self.reader {
            (reader.forge).update(cx, |forge, cx| {
                let commit = forge.head().to_string();
                forge.put(Some(id), unsent, commit, false, cx);
            });
        }
        if let Some(comment) = self.comments.get_mut(thread) {
            comment.state.set_open(true);
        }
        self.scroll_to_first(&[thread], window, cx);
    }
}

#[cfg(test)]
mod tests;
