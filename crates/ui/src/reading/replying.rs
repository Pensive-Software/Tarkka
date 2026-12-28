//! Replying to the threads on a pull request, from the page or the list, in a box that stays until
//! the reply is sent or given up.

use components::ReplyBox;
use gpui::{
    App, Context, Entity, Focusable, Pixels, SharedString, Subscription, Window, div, prelude::*,
};
use model::{DraftReply, EarlierTextArrived, ForgeId, LivePullRequest};

use super::{
    AddComment, Dismiss, ReadingView, WRITING, WriteReply,
    comments::{Comment, CommentId, Status},
    dropped::What,
    lines::RowKind,
    saving::{Saving, why_not_done},
};
use crate::{
    change_after,
    shortcut::shortcut,
    slow_load::SLOW,
    text_input::{Changed, TextInput},
    view_callback,
};

/// The boxes that are open, which the pull request keeps the words of.
#[derive(Default)]
pub(super) struct Replying {
    boxes: Vec<OpenBox>,
    /// The one to bring into view once it's been laid out.
    follow: Option<CommentId>,
}

struct OpenBox {
    thread: ForgeId,
    input: Entity<TextInput>,
    _typed: Subscription,
}

impl Replying {
    fn on(&self, comment: &Comment) -> Option<&OpenBox> {
        let thread = &comment.thread.on_forge.as_ref()?.id;
        self.boxes.iter().find(|it| it.thread == *thread)
    }
}

impl Comment {
    /// Whether the person may reply to it now. The last reply has to be there first.
    pub fn can_reply(&self) -> bool {
        let on_forge = self.thread.on_forge.as_ref();
        let may = self.status == Status::OnForge && on_forge.is_some_and(|it| it.can_reply);
        may && !self.is_answering()
    }

    /// Whether a reply to it is on its way.
    fn is_answering(&self) -> bool {
        let mut comments = self.thread.comments.iter();
        self.status == Status::OnForge && comments.any(|comment| comment.on_forge.is_none())
    }
}

impl ReadingView {
    pub(super) fn start_reply(
        &mut self,
        id: CommentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((forge, thread)) = self.thread_on_forge(id) else {
            return;
        };
        if forge.read(cx).reply_to(&thread).is_none() {
            forge.update(cx, |forge, cx| {
                forge.write_reply(&thread, String::new(), cx)
            });
        }
        self.show_replies(cx);
        let comment = self.comments.get(id);
        if let Some(open) = comment.and_then(|comment| self.replying.on(comment)) {
            window.focus(&open.input.focus_handle(cx), cx);
        }
        if self.lists_open(id) {
            self.comment_list.reveal_end();
        } else {
            if let Some(comment) = self.comments.get_mut(id) {
                comment.state.set_open(true);
            }
            self.replying.follow = Some(id);
        }
        cx.notify();
    }

    /// Does it to the one chosen in the list.
    pub(super) fn reply_to_chosen(
        &mut self,
        _: &WriteReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.chosen_comment().filter(|it| it.can_reply()) {
            Some(comment) => self.start_reply(comment.id, window, cx),
            None => cx.propagate(),
        }
    }

    fn thread_on_forge(&self, id: CommentId) -> Option<(Entity<LivePullRequest>, ForgeId)> {
        let on_forge = self.comments.get(id)?.thread.on_forge.as_ref()?;
        Some((self.reader.as_ref()?.forge.clone(), on_forge.id.clone()))
    }

    /// Has a box for each reply that's being written, whether that was started here or in another
    /// window, and none for those on their way.
    pub(super) fn show_replies(&mut self, cx: &mut Context<Self>) {
        let Some(forge) = self.reader.as_ref().map(|reader| reader.forge.clone()) else {
            return;
        };
        let replies = forge.read(cx).replies().iter();
        let written = replies.filter(|reply| !reply.sending);
        let written: Vec<_> = written
            .filter_map(|reply| {
                let id = self.comments.on_forge(&reply.thread)?.id;
                Some((id, reply.thread.clone(), reply.text.clone()))
            })
            .collect();
        self.replying.boxes.retain(|open| {
            let stays = written.iter().any(|(_, thread, _)| *thread == open.thread);
            if !stays {
                self.put_away = Some(open.input.focus_handle(cx));
            }
            stays
        });
        for (id, thread, text) in written {
            let mut boxes = self.replying.boxes.iter();
            if let Some(open) = boxes.find(|open| open.thread == thread) {
                if *open.input.read(cx).text() != text {
                    (open.input).update(cx, |input, cx| input.set_text(text, cx));
                }
                continue;
            }
            let input = cx.new(|cx| {
                let mut input = TextInput::area(ReplyBox::ROWS..=ReplyBox::ROWS, cx);
                input.set_placeholder("Reply", cx);
                input.set_text(text, cx);
                input
            });
            let (forge, on) = (forge.clone(), thread.clone());
            let typed = cx.subscribe(&input, move |_, input, _: &Changed, cx| {
                let text = input.read(cx).text().to_string();
                forge.update(cx, |forge, cx| forge.write_reply(&on, text, cx));
            });
            self.replying.boxes.push(OpenBox {
                thread,
                input,
                _typed: typed,
            });
            if let Some(comment) = self.comments.get_mut(id) {
                comment.state.set_open(true);
            }
        }
        for comment in self.comments.iter_mut() {
            let id = comment.id;
            comment.saving = match (&comment.saving, comment.is_answering()) {
                _ if comment.status == Status::Unsent => continue,
                (Saving::Saved, true) => Saving::Started {
                    _slow: change_after(SLOW, move |this: &mut Self| this.saving_is_slow(id), cx),
                },
                (Saving::Started { .. } | Saving::Slow, false) => Saving::Saved,
                _ => continue,
            };
            comment.state.rewritten();
        }
        cx.notify();
    }

    pub(super) fn add_reply(&mut self, id: CommentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some((forge, thread)) = self.thread_on_forge(id) else {
            return;
        };
        forge.update(cx, |forge, cx| forge.send_reply(&thread, cx));
        if forge.read(cx).reply_to(&thread).is_none_or(|it| it.sending) {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub(super) fn cancel_reply(
        &mut self,
        id: CommentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((forge, thread)) = self.thread_on_forge(id) else {
            return;
        };
        let reply = forge.update(cx, |forge, cx| forge.take_reply(&thread, cx));
        let place = self.comments.get(id).map(|it| self.place_in_words(it));
        if let Some((reply, place)) = reply.zip(place)
            && !reply.text.trim().is_empty()
        {
            self.offer_back_noting(What::Reply(id, Box::new(reply)), place, cx);
        }
        self.show_replies(cx);
        window.focus(&self.focus_handle, cx);
    }

    /// Puts one that was given up back in its box.
    pub(super) fn bring_reply_back(
        &mut self,
        id: CommentId,
        reply: DraftReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(reader) = &self.reader {
            (reader.forge).update(cx, |forge, cx| forge.put_reply_back(reply, cx));
        }
        self.start_reply(id, window, cx);
    }

    /// The comment whose reply has the keyboard.
    pub(super) fn answered(&self, window: &Window, cx: &App) -> Option<CommentId> {
        let mut boxes = self.replying.boxes.iter();
        let open = boxes.find(|open| open.input.focus_handle(cx).is_focused(window))?;
        Some(self.comments.on_forge(&open.thread)?.id)
    }

    /// Why the last try to send a reply to `comment` failed.
    pub(super) fn reply_problem(&self, comment: &Comment, cx: &App) -> Option<SharedString> {
        let forge = self.reader.as_ref()?.forge.read(cx);
        let reply = forge.reply_to(&self.replying.on(comment)?.thread)?;
        let (error, unsure) = (reply.failed.as_ref()?, reply.may_have_arrived());
        if error.is::<EarlierTextArrived>() {
            return Some("Your first try did arrive, so this isn't sent yet".into());
        }
        Some(why_not_done(error, "sent", unsure, forge.repository()))
    }

    /// Whether the box shows in the card of `comment`, which it doesn't on a closed one. While the
    /// list has the comment open it's there.
    pub(super) fn replies_in_card(&self, comment: &Comment) -> bool {
        let shows = comment.state.is_open() && !self.lists_open(comment.id);
        shows && self.replying.on(comment).is_some()
    }

    /// Whether a box is in the list.
    pub(super) fn replies_in_list(&self) -> bool {
        let chosen = self.chosen_comment();
        self.comment_list.is_open() && chosen.is_some_and(|it| self.replying.on(it).is_some())
    }

    fn lists_open(&self, id: CommentId) -> bool {
        self.comment_list.is_open() && self.comment_list.chosen() == Some(id)
    }

    /// `None` when no reply to `comment` is being written.
    pub(super) fn reply_box(
        &self,
        comment: &Comment,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<ReplyBox> {
        let (id, input) = (comment.id, self.replying.on(comment)?.input.clone());
        let waits = self.reader.as_ref()?.forge.read(cx).replies_join_review();
        let focused = input.focus_handle(cx).is_focused(window);
        let input = div()
            .key_context(WRITING)
            .on_action(cx.listener(move |this, _: &AddComment, window, cx| {
                this.add_reply(id, window, cx);
            }))
            .child(input);
        let reply_box = ReplyBox::new(input)
            .focused(focused)
            .waits(waits)
            .keys(shortcut(&Dismiss, cx), shortcut(&AddComment, cx))
            .on_cancel(view_callback(cx, move |this: &mut Self, window, cx| {
                this.cancel_reply(id, window, cx)
            }))
            .on_add(view_callback(cx, move |this: &mut Self, window, cx| {
                this.add_reply(id, window, cx)
            }));
        Some(reply_box)
    }

    /// Scrolls to show the end of the thread that's being replied to, once it's been laid out.
    pub(super) fn follow_reply(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(id) = self.replying.follow.filter(|_| self.measured.is_some()) else {
            return;
        };
        self.replying.follow = None;
        let mut rows = self.lines.rows.iter();
        let row = rows.position(|row| row.kind == RowKind::Comment(id));
        if let Some((row, band)) = row.zip(self.band(window, cx)) {
            let hidden = self.geometry.bottom(row) - band.bottom;
            if hidden > Pixels::ZERO {
                self.glide(band.scroll + hidden, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests;
