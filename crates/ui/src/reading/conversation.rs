//! What was said about a pull request, at the end of its overview: where each review stands, over
//! every other comment on it as a whole.

mod entry;
mod line_comment;
mod review;

use std::collections::HashMap;

use components::{Button, ButtonStyle, IconName, ThreadCard, ThreadFold, height_at};
use gpui::{AnyElement, Context, Div, Pixels, Window, div, prelude::*};
use model::{PullRequest, Remark};
use theme::{ActiveTheme, Density, Dp, Typeset, dp};

use self::{entry::Entry, review::Review};
use super::{ReadingView, geometry::Geometry, measure::Measured};
use crate::{view_callback, view_callback_with, written::Written};

/// The space over each card and over the line that folds some of them.
const ABOVE: Dp = dp(8.);

#[derive(Default)]
pub(super) struct Conversation {
    reviews: Vec<Review>,
    /// What isn't in one of those, oldest first.
    others: Vec<Entry>,
    /// Whether they show under their line. Without reviews over them they always do.
    others_open: bool,
    /// How many things were said about the pull request as a whole.
    pub said: usize,
    pieces: Vec<Piece>,
    /// Where each of those is on the page, the space above it included.
    places: Geometry,
}

/// What goes on the page, one under the other.
#[derive(Clone, Copy)]
enum Piece {
    Review(usize),
    /// The line the others fold into.
    Fold,
    Other(usize),
}

impl Conversation {
    /// `issues` is what the address of a number such as `#12` starts with.
    pub fn new(full: &PullRequest, issues: &str) -> Self {
        let mut remarks: Vec<&Remark> = full.remarks.iter().collect();
        let reviews = review::reviews(full, issues, &mut remarks);
        let others = remarks.into_iter().map(|remark| {
            let entry = Entry::new(remark, issues);
            match reviews.is_empty() {
                true => entry,
                false => entry.folded(),
            }
        });
        Self {
            others: others.collect(),
            others_open: false,
            said: full.remarks.len(),
            pieces: Vec::new(),
            places: Geometry::default(),
            reviews,
        }
    }

    /// Leaves what's in both as open or folded as it `was`.
    pub fn following(mut self, was: Self) -> Self {
        let others_showed = was.reviews.is_empty() && !was.others.is_empty();
        self.others_open = was.others_open || others_showed;
        let reviews = was.reviews.into_iter().map(|review| review.entry);
        let entries = reviews.chain(was.others);
        let mut known: HashMap<_, _> = entries
            .filter_map(|entry| Some((entry.id.clone()?, entry)))
            .collect();
        for entry in self.entries_mut() {
            if let Some(was) = entry.id.as_ref().and_then(|id| known.remove(id)) {
                entry.follow(was);
            }
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.reviews.is_empty() && self.others.is_empty()
    }

    fn entries_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        let reviews = self.reviews.iter_mut().map(|review| &mut review.entry);
        reviews.chain(&mut self.others)
    }

    pub fn written(&mut self) -> impl Iterator<Item = &mut Written> {
        self.entries_mut().map(|entry| &mut entry.written)
    }

    fn shown(&self) -> Vec<Piece> {
        let folds = !self.reviews.is_empty() && !self.others.is_empty();
        let others = match folds && !self.others_open {
            true => 0,
            false => self.others.len(),
        };
        (0..self.reviews.len())
            .map(Piece::Review)
            .chain(folds.then_some(Piece::Fold))
            .chain((0..others).map(Piece::Other))
            .collect()
    }

    fn entry(&self, piece: Piece) -> Option<&Entry> {
        match piece {
            Piece::Review(at) => self.reviews.get(at).map(|review| &review.entry),
            Piece::Other(at) => self.others.get(at),
            Piece::Fold => None,
        }
    }

    fn entry_mut(&mut self, piece: Piece) -> Option<&mut Entry> {
        match piece {
            Piece::Review(at) => self.reviews.get_mut(at).map(|review| &mut review.entry),
            Piece::Other(at) => self.others.get_mut(at),
            Piece::Fold => None,
        }
    }

    /// Puts the cards under each other, the first of them `above` down. Returns where they end.
    pub fn place(&mut self, above: Pixels, density: &Density, window: &Window) -> Pixels {
        let fold = (ABOVE + ThreadFold::height(density)).to_pixels(window.rem_size());
        self.pieces = self.shown();
        let heights = self.pieces.iter().map(|&piece| {
            let entry = self.entry(piece);
            entry.map_or(fold, |entry| entry.state.height())
        });
        self.places = Geometry::under(above, heights, window);
        self.places.height()
    }

    fn height(&self) -> Pixels {
        self.places.height() - self.places.top(0)
    }
}

impl ReadingView {
    /// What goes over the cards, with a way to the newest when they don't fit on the page.
    pub(super) fn conversation_title(
        &self,
        conversation: &Conversation,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let (title, count) = match conversation.reviews.len() {
            0 => ("Conversation", conversation.others.len()),
            reviews => ("Reviews", reviews),
        };
        let page = self.bounds.get().map(|page| page.size.height);
        // The line the others fold into says what's newest.
        let long = conversation.reviews.is_empty()
            && page.is_some_and(|page| conversation.height() > page);
        let newest = long.then(|| {
            Button::new("newest-remark", "Newest")
                .icon(IconName::ArrowDown)
                .style(ButtonStyle::Quiet)
                .small()
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.go_to_newest(window, cx);
                }))
        });
        div()
            .flex()
            .items_center()
            .gap_2()
            .mt(dp(6.))
            // As tall without the button.
            .h(density.row_height)
            .child(
                div()
                    .typeset(density.title)
                    .text_color(colors.text_strong)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(colors.text_muted)
                    .child(count.to_string()),
            )
            .children(newest)
    }

    /// Only drawing a card tells how tall it is. Skips those that were measured as they are now.
    /// Returns whether any wasn't. Only for while the page draws.
    pub(super) fn measure_remarks(
        &mut self,
        measured: Measured,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(overview) = &self.overview else {
            return false;
        };
        let conversation = &overview.conversation;
        let changed = conversation.shown().into_iter().filter(|&piece| {
            let entry = conversation.entry(piece);
            entry.is_some_and(|entry| !entry.state.is_measured(measured))
        });
        let cards = changed.map(|piece| {
            let card = self.piece(conversation, piece, width, cx);
            (piece, card)
        });
        let cards: Vec<_> = cards.collect();
        let any = !cards.is_empty();
        for (piece, card) in cards {
            let height = height_at(width, card, window, cx);
            let overview = self.overview.as_mut();
            if let Some(entry) = overview.and_then(|it| it.conversation.entry_mut(piece)) {
                entry.state.measure(measured, height);
            }
        }
        any
    }

    /// The parts that show between `top` and `bottom`, each with where it goes.
    pub(super) fn remarks_between(
        &self,
        conversation: &Conversation,
        (top, bottom): (Pixels, Pixels),
        width: Pixels,
        cx: &Context<Self>,
    ) -> Vec<(Pixels, AnyElement)> {
        let Conversation { pieces, places, .. } = conversation;
        if pieces.is_empty() || bottom < places.top(0) {
            return Vec::new();
        }
        let shown = places.row_at(top)..=places.row_at(bottom);
        let parts = shown.map(|at| {
            let part = self.piece(conversation, pieces[at], width, cx);
            (places.top(at), part)
        });
        parts.collect()
    }

    fn piece(
        &self,
        conversation: &Conversation,
        piece: Piece,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let part = match piece {
            Piece::Review(at) => self.review_card(at, &conversation.reviews[at], width, cx),
            Piece::Fold => self.others_fold(conversation, cx).into_any_element(),
            Piece::Other(at) => self
                .entry_card(piece, &conversation.others[at], width, cx)
                .into_any_element(),
        };
        let part = div()
            .debug_selector(move || match piece {
                Piece::Review(_) => "review".into(),
                Piece::Fold => "others".into(),
                Piece::Other(_) => "remark".into(),
            })
            .child(part);
        div().pt(ABOVE).child(part).into_any_element()
    }

    fn others_fold(&self, conversation: &Conversation, cx: &Context<Self>) -> ThreadFold {
        let now = self.projects.read(cx).now();
        let label = match conversation.others.len() {
            1 => "1 other comment".into(),
            count => format!("{count} other comments"),
        };
        let last = conversation.others.last();
        let last = last.filter(|_| !conversation.others_open);
        let toggle = view_callback(cx, |this: &mut Self, _, cx| this.toggle_others(cx));
        ThreadFold::new("others", label, last.map(|entry| entry.said(now)), toggle)
    }

    pub(super) fn toggle_others(&mut self, cx: &mut Context<Self>) {
        if let Some(overview) = &mut self.overview {
            let conversation = &mut overview.conversation;
            conversation.others_open = !conversation.others_open;
            overview.measure_again();
        }
        cx.notify();
    }

    fn entry_card(
        &self,
        piece: Piece,
        entry: &Entry,
        width: Pixels,
        cx: &Context<Self>,
    ) -> ThreadCard {
        let id = match piece {
            Piece::Review(at) => ("review", at),
            Piece::Fold => ("others", 0),
            Piece::Other(at) => ("remark", at),
        };
        let now = self.projects.read(cx).now();
        let counts = matches!(piece, Piece::Review(_));
        let thread = entry
            .thread(id, counts, now, width, cx)
            .on_turn(view_callback_with(
                cx,
                move |this: &mut Self, part, _, cx| {
                    this.change_entry(piece, |entry| entry.state.turn(part), cx)
                },
            ));
        ThreadCard::new(thread).when(entry.folds, |card| {
            card.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.change_entry(piece, |entry| entry.state.toggle(), cx)
            }))
        })
    }

    fn change_entry(
        &mut self,
        piece: Piece,
        change: impl FnOnce(&mut Entry),
        cx: &mut Context<Self>,
    ) {
        let overview = self.overview.as_mut();
        if let Some(entry) = overview.and_then(|it| it.conversation.entry_mut(piece)) {
            change(entry);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
