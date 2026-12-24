//! The comments under the code they're on: each one's card, and opening, coloring or deleting it.

use std::collections::HashMap;

use components::{CommentCard, Part};
use gpui::{App, Context, Pixels, Window, prelude::*};
use model::DiffLine;

use super::{
    ReadingView,
    comments::{Coloring, Comment, CommentId},
    dropped::What,
    lines::RowKind,
    measure::Measured,
    picking::Pick,
};
use crate::{view_callback, view_callback_with, written::Replaced};

/// How tall each comment's card is, which only drawing it tells.
#[derive(Default)]
pub(super) struct CardHeights {
    /// What they follow from.
    measured: Option<Measured>,
    known: HashMap<CommentId, Pixels>,
}

impl CardHeights {
    pub fn get(&self, id: CommentId) -> Option<Pixels> {
        self.known.get(&id).copied()
    }

    /// Has a card measured again, as when some of it opened.
    fn forget(&mut self, id: CommentId) {
        self.known.remove(&id);
    }
}

impl ReadingView {
    /// Opens or closes a comment in the code.
    pub(super) fn toggle_thread(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.open = !comment.open;
        }
        self.card_heights.forget(id);
        cx.notify();
    }

    /// Opens or closes a part of one of a thread's comments.
    pub(super) fn turn_part(&mut self, id: CommentId, part: (usize, Part), cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.turn(part);
        }
        self.card_heights.forget(id);
        cx.notify();
    }

    /// Works out how tall the cards are that haven't been measured as they are now, and has the
    /// page measured with them. Only for while the page draws.
    pub(super) fn measure_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measured) = self.measurements(window, cx) else {
            return;
        };
        if self.card_heights.measured != Some(measured) {
            self.card_heights = CardHeights {
                measured: Some(measured),
                known: HashMap::new(),
            };
        }
        let cards = self.comments.rows().filter_map(|row| match row.kind {
            RowKind::Comment(id) if self.card_heights.get(id).is_none() => {
                Some((id, self.comment_card(id, measured.width, cx)?))
            }
            _ => None,
        });
        for (id, card) in cards.collect::<Vec<_>>() {
            let height = card.height(window, cx);
            self.card_heights.known.insert(id, height);
            self.measured = None;
        }
    }

    /// Shows what's suggested in the comments that are new, or on lines that changed, beside those
    /// lines, and starts coloring their code.
    pub(super) fn color_comments(&mut self, cx: &mut Context<Self>) {
        for id in self.comments.take_uncolored() {
            let Some(comment) = self.comments.get(id) else {
                continue;
            };
            let replaced = self.replaced_by(comment, cx);
            let coloring = comment.coloring.as_ref();
            if coloring.is_some_and(|coloring| coloring.replaced == replaced) {
                continue;
            }
            let path = comment.thread.path.to_string_lossy().into_owned();
            let Some(comment) = self.comments.get_mut(id) else {
                continue;
            };
            let mut colorings = Vec::new();
            for (index, written) in comment.written.iter_mut().enumerate() {
                written.compare(replaced.as_ref());
                let coloring = written.coloring(Some(path.clone()));
                colorings.extend(coloring.map(|coloring| (index, coloring)));
            }
            if colorings.is_empty() {
                continue;
            }
            let looks = cx.background_spawn(async move {
                let looks = colorings.into_iter();
                looks.map(|(index, color)| (index, color())).collect()
            });
            let task = cx.spawn(async move |this, cx| {
                let looks = looks.await;
                this.update(cx, |this, cx| {
                    if let Some(comment) = this.comments.get_mut(id) {
                        comment.set_looks(looks);
                        cx.notify();
                    }
                })
                .ok();
            });
            comment.coloring = Some(Coloring {
                replaced,
                _task: task,
            });
            // A suggestion may take more lines than before, or fewer.
            self.card_heights.forget(id);
        }
    }

    /// The lines a suggestion in `comment` would replace, when its file has them all.
    fn replaced_by(&self, comment: &Comment, cx: &App) -> Option<Replaced> {
        let (DiffLine::New(first), DiffLine::New(last)) = comment.lines()? else {
            return None;
        };
        let document = self.files[comment.file?].file.document.as_ref()?.read(cx);
        if last >= document.line_count() {
            return None;
        }
        let text = (first..=last).map(|line| {
            let line = document.text().line(line).to_string();
            format!("{}\n", line.trim_end_matches(['\r', '\n']))
        });
        Some(Replaced {
            text: text.collect(),
            first: first + 1,
        })
    }

    pub(super) fn delete_comment(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.remove(id) else {
            return;
        };
        match comment.file.zip(comment.lines()) {
            Some((file, (from, to))) => {
                self.offer_back(What::Comment(comment), Pick { file, from, to }, cx)
            }
            None => {
                let path = &comment.thread.path;
                let name = path.file_name().unwrap_or(path.as_os_str());
                let place = format!("On old code in {}", name.to_string_lossy());
                self.offer_back_from(What::Comment(comment), place, cx);
            }
        }
        self.lay_out();
        cx.notify();
    }

    /// A comment as a page `width` wide shows it, under its lines.
    pub(super) fn comment_card(
        &self,
        id: CommentId,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Option<CommentCard> {
        let comment = self.comments.get(id)?;
        let card = CommentCard::new(("comment", id), comment.said(), width)
            .open(comment.open)
            .current(self.comment_list.chosen() == Some(id))
            .on_turn(view_callback_with(
                cx,
                move |this: &mut Self, part, _, cx| this.turn_part(id, part, cx),
            ));
        Some(match comment.unsent {
            true => card
                .changeable(
                    view_callback(cx, move |this: &mut Self, window, cx| {
                        this.edit_comment(id, window, cx)
                    }),
                    view_callback(cx, move |this: &mut Self, _, cx| {
                        this.delete_comment(id, cx)
                    }),
                )
                .when(self.subject.number().is_some(), CommentCard::not_sent),
            false => card.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_thread(id, cx)
            })),
        })
    }
}
