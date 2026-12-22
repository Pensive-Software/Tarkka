//! The comments under the code they're on: each one's card, and opening or deleting it.

use components::{CommentCard, Said};
use gpui::Context;

use super::{ReadingView, comments::CommentId, dropped::What, picking::Pick};
use crate::view_callback;

impl ReadingView {
    /// Opens or closes a comment in the code.
    pub(super) fn toggle_thread(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.open = !comment.open;
        }
        self.measured = None;
        cx.notify();
    }

    pub(super) fn delete_comment(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.remove(id) else {
            return;
        };
        if let Some((file, (from, to))) = comment.file.zip(comment.lines()) {
            self.offer_back(What::Comment(comment), Pick { file, from, to }, cx);
        }
        self.lay_out();
        cx.notify();
    }

    /// A comment as the page shows it, under its lines.
    pub(super) fn comment_card(&self, id: CommentId, cx: &Context<Self>) -> Option<CommentCard> {
        let comment = self.comments.get(id)?;
        let said: Vec<Said> = comment.said().collect();
        let card = CommentCard::new(("comment", id), said)
            .open(comment.open)
            .current(self.comment_list.chosen() == Some(id));
        Some(match comment.unsent {
            true => card.unsent(
                view_callback(cx, move |this: &mut Self, window, cx| {
                    this.edit_comment(id, window, cx)
                }),
                view_callback(cx, move |this: &mut Self, _, cx| {
                    this.delete_comment(id, cx)
                }),
            ),
            false => card.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_thread(id, cx)
            })),
        })
    }
}
