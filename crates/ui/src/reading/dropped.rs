//! Comments that were given up on or deleted, each with a toast that offers it back for a while.

use components::{Toast, Tone};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use model::{Countdown, UNDO_FOR};
use theme::{ActiveTheme, dp};

use super::{
    ReadingView, UndoDrop,
    comments::{Comment, CommentId, Status},
    lines::RowKind,
    picking::Pick,
    snippet::numbers,
    step_bar,
};
use crate::{view_callback, view_callback_with};

pub(super) enum What {
    Draft {
        pick: Pick,
        text: String,
        /// The comment that the one being written was going to change.
        edits: Option<CommentId>,
    },
    Comment(Box<Comment>),
}

struct Drop {
    id: usize,
    what: What,
    /// Where it was, for the toast.
    place: SharedString,
    countdown: Countdown,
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
        self.all.iter_mut().filter_map(|drop| match &mut drop.what {
            What::Comment(comment) => Some(&mut **comment),
            What::Draft { .. } => None,
        })
    }

    pub fn keep(&mut self, mut keeps: impl FnMut(&mut What) -> bool) {
        self.all.retain_mut(|drop| keeps(&mut drop.what));
    }

    fn take(&mut self, id: usize) -> Option<Drop> {
        let at = self.all.iter().position(|drop| drop.id == id)?;
        Some(self.all.remove(at))
    }
}

impl ReadingView {
    /// `pick` is where it was. The offer lasts until its time runs out.
    pub(super) fn offer_back(&mut self, what: What, pick: Pick, cx: &mut Context<Self>) {
        let name = self.files[pick.file].file.change.name();
        let rows = self.pick_rows(pick);
        let place = match rows.and_then(|rows| numbers(&self.lines, rows)) {
            Some(lines) if lines.contains('-') => format!("On lines {lines} of {name}"),
            Some(line) => format!("On line {line} of {name}"),
            None => format!("On removed code in {name}"),
        };
        self.offer_back_from(what, place, cx);
    }

    /// Takes where it was in words.
    pub(super) fn offer_back_from(&mut self, what: What, place: String, cx: &mut Context<Self>) {
        let id = self.dropped.next;
        self.dropped.next += 1;
        self.dropped.all.push(Drop {
            id,
            what,
            place: place.into(),
            countdown: Countdown::new(UNDO_FOR),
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
        match drop.what {
            What::Draft { pick, text, edits } => {
                self.close_comments(false, window, cx);
                // One that's being written makes way, and is offered back in turn.
                self.cancel_writing(window, cx);
                let unsent = |was: &Comment| was.status == Status::Unsent;
                let was = edits.filter(|&id| self.comments.get(id).is_some_and(unsent));
                let was = was.and_then(|id| self.comments.remove(id));
                self.start_writing(pick, text, was, window, cx);
            }
            What::Comment(comment) => {
                let kind = RowKind::Comment(comment.id);
                self.comments.restore(*comment);
                self.lay_out();
                if let Some(row) = self.lines.rows.iter().position(|row| row.kind == kind) {
                    self.pinned = true;
                    self.scroll_to_row(row, window, cx);
                }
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
            let title = match drop.what {
                What::Draft { edits: None, .. } => "Discarded your comment",
                What::Draft { edits: Some(_), .. } => "Discarded your edit",
                What::Comment(_) => "Deleted your comment",
            };
            let countdown = &drop.countdown;
            let toast = Toast::new(("dropped", id), Tone::Neutral, title)
                .note(drop.place.clone())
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
            div().flex().max_w_full().occlude().child(toast)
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
