//! The boxes for replying to the threads of a pull request, on the page and in the comments list.
//!
//! The text of a reply is kept in [`LivePullRequest::replies`], not here. A reply that isn't sent is
//! still there when the page is closed and opened again, and every window that shows the pull
//! request has a box with the same text.

use components::{ReplyBox, SENT_FOR};
use gpui::{
    App, Context, Entity, Focusable, Pixels, SharedString, Subscription, Window, div, prelude::*,
};
use model::{DraftReply, EarlierTextArrived, ForgeId, LivePullRequest, WriteProblem};

use super::{
    AddComment, Dismiss, ReadingView, WRITING, WriteReply,
    comments::{Comment, CommentId, Status},
    dropped::What,
    lines::RowKind,
    saving::{Saving, why_not_done},
};
use crate::{
    shortcut::shortcut,
    slow_load::SLOW,
    text_input::{Changed, TextInput},
    view_callback,
};

#[derive(Default)]
pub(super) struct Replying {
    boxes: Vec<OpenBox>,
    /// The thread whose reply box was just opened, until the page has scrolled to the box.
    scroll_to: Option<CommentId>,
}

struct OpenBox {
    thread: ForgeId,
    input: Entity<TextInput>,
    _typed: Subscription,
}

impl Replying {
    fn box_on(&self, comment: &Comment) -> Option<&OpenBox> {
        let thread = &comment.thread.on_forge.as_ref()?.id;
        self.boxes.iter().find(|it| it.thread == *thread)
    }
}

impl Comment {
    /// Whether GitHub lets the person reply to this thread. While one reply is being sent, they
    /// have to wait before they can start another.
    pub fn can_reply(&self) -> bool {
        let on_forge = self.thread.on_forge.as_ref();
        let may = self.status == Status::OnForge && on_forge.is_some_and(|it| it.can_reply);
        may && !self.is_sending_reply()
    }

    /// The thread shows a reply while it's being sent, but the reply has no id from GitHub yet.
    pub(super) fn is_sending_reply(&self) -> bool {
        let mut comments = self.thread.comments.iter();
        self.status == Status::OnForge && comments.any(|comment| comment.on_forge.is_none())
    }

    /// The reply that `forge` just finished sending. `None` if sending failed, or if the reply is
    /// waiting in the person's review.
    fn sent_reply(&self, forge: &LivePullRequest) -> Option<ForgeId> {
        if forge.reply_to(&self.thread.on_forge.as_ref()?.id).is_some() {
            return None;
        }
        let me = &forge.known().full()?.me;
        let mut comments = self.thread.comments.iter();
        let reply = comments.rfind(|comment| comment.author == *me)?;
        let on_forge = reply.on_forge.as_ref()?;
        (!on_forge.pending).then(|| on_forge.id.clone())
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
        if let Some(open) = comment.and_then(|comment| self.replying.box_on(comment)) {
            window.focus(&open.input.focus_handle(cx), cx);
        }
        if self.is_open_in_list(id) {
            self.comment_list.reveal_end();
        } else {
            if let Some(comment) = self.comments.get_mut(id) {
                comment.state.set_open(true);
            }
            self.replying.scroll_to = Some(id);
        }
        cx.notify();
    }

    /// The key for this works on the thread that's selected in the comments list.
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

    pub(super) fn thread_on_forge(
        &self,
        id: CommentId,
    ) -> Option<(Entity<LivePullRequest>, ForgeId)> {
        let on_forge = self.comments.get(id)?.thread.on_forge.as_ref()?;
        Some((self.reader.as_ref()?.forge.clone(), on_forge.id.clone()))
    }

    /// Opens a box for each reply that's being written, including those from another window or from
    /// before the page was closed. Closes the box of a reply that's being sent or was discarded.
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
        let live = forge.read(cx);
        self.dropped.keep(|what| match what {
            What::DeletedReply { reply, .. } => !live.is_in_thread(reply),
            _ => true,
        });
        for comment in self.comments.iter_mut() {
            let id = comment.id;
            comment.saving = match (&comment.saving, comment.is_sending_reply()) {
                _ if comment.status == Status::Unsent => continue,
                (Saving::Saved | Saving::ReplySent { .. }, true) => Saving::Started {
                    _slow: Self::change_saving_after(SLOW, id, Saving::Slow, cx),
                },
                (Saving::Started { .. } | Saving::Slow, false) => {
                    match comment.sent_reply(forge.read(cx)) {
                        Some(reply) => Saving::ReplySent {
                            reply,
                            _over: Self::change_saving_after(SENT_FOR, id, Saving::Saved, cx),
                        },
                        None => Saving::Saved,
                    }
                }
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
            && reply.says_something_new()
        {
            self.offer_back_noting(
                What::Reply {
                    thread: id,
                    reply: Box::new(reply),
                },
                place,
                cx,
            );
        }
        self.show_replies(cx);
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn write_reply_again(
        &mut self,
        id: CommentId,
        reply: DraftReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // If the box already has a reply, that reply goes to a toast with its own Undo.
        self.cancel_reply(id, window, cx);
        if let Some(reader) = &self.reader {
            (reader.forge).update(cx, |forge, cx| forge.put_reply_back(reply, cx));
        }
        self.start_reply(id, window, cx);
    }

    /// The thread whose reply box has focus.
    pub(super) fn focused_reply_box(&self, window: &Window, cx: &App) -> Option<CommentId> {
        let mut boxes = self.replying.boxes.iter();
        let open = boxes.find(|open| open.input.focus_handle(cx).is_focused(window))?;
        Some(self.comments.on_forge(&open.thread)?.id)
    }

    /// Why the reply in the box of `comment` couldn't be sent, or why a reply in the thread couldn't
    /// be deleted.
    pub(super) fn reply_problem(&self, comment: &Comment, cx: &App) -> Option<SharedString> {
        let forge = self.reader.as_ref()?.forge.read(cx);
        if let Some(error) = forge.not_deleted(&comment.thread.on_forge.as_ref()?.id) {
            let may_be = matches!(error.downcast_ref(), Some(WriteProblem::Unanswered));
            return Some(why_not_done(error, "deleted", may_be, forge.repository()));
        }
        let reply = forge.reply_to(&self.replying.box_on(comment)?.thread)?;
        let (error, may_be_sent) = (reply.failed.as_ref()?, reply.may_have_arrived());
        if error.is::<EarlierTextArrived>() {
            return Some("Your earlier text was sent already, so this isn't sent yet".into());
        }
        Some(why_not_done(error, "sent", may_be_sent, forge.repository()))
    }

    /// Whether the thread's card on the page has its reply box. While the thread is open in the
    /// comments list, the box is in the list instead.
    pub(super) fn shows_reply_box_in_card(&self, comment: &Comment) -> bool {
        let shows = comment.state.is_open() && !self.is_open_in_list(comment.id);
        shows && self.replying.box_on(comment).is_some()
    }

    pub(super) fn shows_reply_box_in_list(&self) -> bool {
        let chosen = self.chosen_comment();
        self.comment_list.is_open() && chosen.is_some_and(|it| self.replying.box_on(it).is_some())
    }

    fn is_open_in_list(&self, id: CommentId) -> bool {
        self.comment_list.is_open() && self.comment_list.chosen() == Some(id)
    }

    /// `None` when no reply to `comment` is being written.
    pub(super) fn reply_box(
        &self,
        comment: &Comment,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<ReplyBox> {
        let (id, input) = (comment.id, self.replying.box_on(comment)?.input.clone());
        let (forge, thread) = self.thread_on_forge(id)?;
        let joins_review = forge.read(cx).joins_review(&thread);
        let focused = input.focus_handle(cx).is_focused(window);
        let input = div()
            .key_context(WRITING)
            .on_action(cx.listener(move |this, _: &AddComment, window, cx| {
                this.add_reply(id, window, cx);
            }))
            .child(input);
        let reply_box = ReplyBox::new(input)
            .focused(focused)
            .joins_review(joins_review)
            .keys(shortcut(&Dismiss, cx), shortcut(&AddComment, cx))
            .on_cancel(view_callback(cx, move |this: &mut Self, window, cx| {
                this.cancel_reply(id, window, cx)
            }))
            .on_add(view_callback(cx, move |this: &mut Self, window, cx| {
                this.add_reply(id, window, cx)
            }));
        Some(reply_box)
    }

    /// Scrolls a reply box that was just opened into view. This has to wait until the page has been
    /// laid out with the box.
    pub(super) fn scroll_to_reply_box(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(id) = self.replying.scroll_to.filter(|_| self.measured.is_some()) else {
            return;
        };
        self.replying.scroll_to = None;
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
pub(super) mod tests;
