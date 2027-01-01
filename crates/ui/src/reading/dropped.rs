//! Comments that were given up on, deleted or copied away, with toasts that offer them back for a
//! while.

use std::{cell::Cell, rc::Rc};

use components::{Toast, Tone};
use gpui::{AnyElement, Bounds, Context, Pixels, SharedString, Window, div, prelude::*};
use model::{Countdown, DraftReply, PendingId, UNDO_FOR};
use theme::{ActiveTheme, dp};

use super::{
    ReadingView, UndoDrop,
    comments::{Comment, CommentId, Status},
    lines::RowKind,
    noted_bounds,
    snippet::numbers,
    step_bar,
    writing::Target,
};
use crate::{view_callback, view_callback_with};

pub(super) enum What {
    Draft {
        target: Target,
        text: String,
        /// The comment that the one being written was going to change.
        edits: Option<CommentId>,
    },
    Deleted(Vec<Comment>),
    Copied(Vec<Comment>),
    Reply {
        thread: CommentId,
        reply: Box<DraftReply>,
    },
    DeletedReply {
        thread: CommentId,
        reply: Box<DraftReply>,
    },
}

struct Drop {
    id: usize,
    what: What,
    /// What the toast says under its title.
    note: SharedString,
    countdown: Countdown,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

#[derive(Default)]
pub(super) struct Dropped {
    /// The one dropped last is at the end.
    all: Vec<Drop>,
    next: usize,
}

impl Dropped {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn comments_mut(&mut self) -> impl Iterator<Item = &mut Comment> {
        self.all.iter_mut().flat_map(|drop| match &mut drop.what {
            What::Deleted(comments) | What::Copied(comments) => comments.as_mut_slice(),
            What::Draft { .. } | What::Reply { .. } | What::DeletedReply { .. } => &mut [],
        })
    }

    /// Takes back a comment that the forge didn't delete.
    pub fn take_comment(&mut self, id: PendingId) -> Option<Comment> {
        let is_it =
            |drop: &Drop| matches!(&drop.what, What::Deleted(it) if it[0].pending == Some(id));
        let at = self.all.iter().position(is_it)?;
        match self.all.remove(at).what {
            What::Deleted(mut comments) => comments.pop(),
            _ => None,
        }
    }

    pub fn keep(&mut self, mut keeps: impl FnMut(&mut What) -> bool) {
        self.all.retain_mut(|drop| keeps(&mut drop.what));
    }

    /// Where the toasts are.
    pub fn places(&self) -> impl Iterator<Item = &Cell<Option<Bounds<Pixels>>>> {
        self.all.iter().map(|drop| &*drop.bounds)
    }

    fn take(&mut self, id: usize) -> Option<Drop> {
        let at = self.all.iter().position(|drop| drop.id == id)?;
        Some(self.all.remove(at))
    }
}

impl ReadingView {
    /// Takes comments off the page, and leaves it on the lines it shows.
    pub(super) fn take_off(&mut self, ids: &[CommentId]) -> Vec<Comment> {
        let comments = ids
            .iter()
            .filter_map(|&id| self.comments.remove(id))
            .collect();
        self.lay_out_in_place();
        comments
    }

    /// `target` is where it was. The offer lasts until its time runs out.
    pub(super) fn offer_back(&mut self, what: What, target: Target, cx: &mut Context<Self>) {
        self.offer_back_noting(what, self.target_in_words(target), cx);
    }

    fn target_in_words(&self, target: Target) -> String {
        let name = self.files[target.file()].file.change.name();
        let Target::Lines(pick) = target else {
            return format!("On all of {name}");
        };
        let rows = self.pick_rows(pick);
        match rows.and_then(|rows| numbers(&self.lines, rows)) {
            Some(lines) if lines.contains('-') => format!("On lines {lines} of {name}"),
            Some(line) => format!("On line {line} of {name}"),
            None => format!("On removed code in {name}"),
        }
    }

    pub(super) fn place_in_words(&self, comment: &Comment) -> String {
        if let Some(target) = comment.target() {
            return self.target_in_words(target);
        }
        let path = &comment.thread.path;
        let name = path.file_name().unwrap_or(path.as_os_str());
        let on = match comment.is_on_file() {
            true => "On all of",
            false => "On old code in",
        };
        format!("{on} {}", name.to_string_lossy())
    }

    /// The toast says `note` under its title.
    pub(super) fn offer_back_noting(&mut self, what: What, note: String, cx: &mut Context<Self>) {
        let id = self.dropped.next;
        self.dropped.next += 1;
        self.dropped.all.push(Drop {
            id,
            what,
            note: note.into(),
            countdown: Countdown::new(UNDO_FOR),
            bounds: Rc::default(),
        });
        self.hold_drop(id, false, cx);
    }

    /// The time doesn't run out while it's `held`, as while the pointer is on the toast.
    fn hold_drop(&mut self, id: usize, held: bool, cx: &mut Context<Self>) {
        let mut drops = self.dropped.all.iter_mut();
        let Some(drop) = drops.find(|drop| drop.id == id) else {
            return;
        };
        // A repeated hover event changes nothing.
        match (held, drop.countdown.held()) {
            (true, false) => drop.countdown.hold(cx),
            (false, true) => drop.countdown.run(cx, move |this, cx| {
                this.dropped.take(id);
                cx.notify();
            }),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn undo_drop(&mut self, _: &UndoDrop, window: &mut Window, cx: &mut Context<Self>) {
        match self.dropped.all.last().map(|drop| drop.id) {
            Some(id) => self.bring_back(id, window, cx),
            None => cx.propagate(),
        }
    }

    fn bring_back(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drop) = self.dropped.take(id) else {
            return;
        };
        if let What::Reply { thread, .. } | What::DeletedReply { thread, .. } = &drop.what
            && (self.comments.get(*thread)).is_some_and(Comment::is_sending_reply)
        {
            // A thread has room for one reply that isn't sent yet, so the toast stays until the
            // other reply is.
            return self.dropped.all.push(drop);
        }
        match drop.what {
            What::Draft {
                target,
                text,
                edits,
            } => {
                self.close_comments(false, window, cx);
                // One that's being written makes way, and is offered back in turn.
                self.cancel_writing(window, cx);
                let unsent = |was: &Comment| was.status == Status::Unsent;
                let was = edits.filter(|&id| self.comments.get(id).is_some_and(unsent));
                let was = was.and_then(|id| self.comments.remove(id));
                self.start_writing(target, text, was, window, cx);
            }
            What::Deleted(comments) | What::Copied(comments) => {
                let ids: Vec<_> = comments.iter().map(|comment| comment.id).collect();
                for (comment, &id) in comments.into_iter().zip(&ids) {
                    self.comments.restore(comment);
                    self.save(id, false, cx);
                }
                self.lay_out();
                let mut rows = self.lines.rows.iter();
                if let Some(row) = rows
                    .position(|row| matches!(row.kind, RowKind::Comment(id) if ids.contains(&id)))
                {
                    self.pinned = true;
                    self.scroll_to_row(row, window, cx);
                }
            }
            What::Reply { thread, reply } => self.write_reply_again(thread, *reply, window, cx),
            What::DeletedReply { thread, reply } => {
                self.undo_deleting_reply(thread, *reply, window, cx)
            }
        }
        cx.notify();
    }

    /// Puts the one dropped last lowest.
    pub(super) fn dropped_toasts(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.dropped.all.is_empty() {
            return None;
        }
        let toasts = self.dropped.all.iter().map(|drop| {
            let id = drop.id;
            let title = match &drop.what {
                What::Draft { edits: None, .. } => "Discarded your comment".into(),
                What::Draft { edits: Some(_), .. } => "Discarded your edit".into(),
                What::Deleted(_) => "Deleted your comment".into(),
                What::Copied(comments) => match comments.len() {
                    1 => "Discarded your comment".into(),
                    count => format!("Discarded {count} comments"),
                },
                What::DeletedReply { .. } => "Deleted your reply".into(),
                What::Reply { reply, .. } if reply.changes().is_some() => {
                    "Discarded your edit".into()
                }
                What::Reply { .. } => "Discarded your reply".into(),
            };
            let countdown = &drop.countdown;
            let toast = Toast::new(("dropped", id), Tone::Neutral, title)
                .note(drop.note.clone())
                .timer(UNDO_FOR, countdown.left(), countdown.running_since())
                .action(
                    "Undo",
                    view_callback(cx, move |this: &mut Self, window, cx| {
                        this.bring_back(id, window, cx)
                    }),
                )
                .on_close(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.dropped.take(id);
                    cx.notify();
                }))
                .on_hover(view_callback_with(
                    cx,
                    move |this: &mut Self, hovered, _, cx| this.hold_drop(id, hovered, cx),
                ));
            // In a row of its own, it gets narrower where there's no room for all of it.
            let bounds = noted_bounds(&drop.bounds);
            (div().relative().flex().max_w_full())
                .child(bounds)
                .child(toast)
        });
        let corner = div()
            .absolute()
            .left_3()
            .right_3()
            // Clear of the step bar, which a narrow page has under them.
            .bottom(step_bar::room(cx.density()) + dp(12.))
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .font_family(cx.theme().fonts.ui.clone())
            .children(toasts);
        Some(corner.into_any_element())
    }
}
