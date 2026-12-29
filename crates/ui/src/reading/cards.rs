//! The comments under the code they're on: each one's card, and opening, coloring or deleting it.

#[cfg(any(test, feature = "mocks"))]
use components::DiffRow;
use components::{CommentCard, Part};
use gpui::{App, Context, Pixels, Window, prelude::*};
#[cfg(any(test, feature = "mocks"))]
use gpui::{Point, point};
use model::DiffLine;
#[cfg(any(test, feature = "mocks"))]
use theme::dp;

use super::{
    ReadingView,
    comments::{Coloring, Comment, CommentId, Status},
    dropped::What,
    lines::RowKind,
    saving::Saving,
    thread_state::Drawn,
};
use crate::{view_callback, view_callback_with, written::Replaced};

impl ReadingView {
    pub(super) fn toggle_thread(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.state.toggle();
        }
        cx.notify();
    }

    pub(super) fn turn_part(&mut self, id: CommentId, part: (usize, Part), cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.state.turn(part);
        }
        cx.notify();
    }

    /// Only drawing a card tells how tall it is. Skips those that were measured as they are now, and
    /// has the page measured with the rest. Only for while the page draws.
    pub(super) fn measure_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measured) = self.measurements(window, cx) else {
            return;
        };
        let cards = self.comments.rows().filter_map(|row| {
            let RowKind::Comment(id) = row.kind else {
                return None;
            };
            let comment = self.comments.get(id)?;
            let drawn = Drawn {
                page: measured,
                has_reply_box: self.shows_reply_box_in_card(comment),
            };
            let known = comment.state.is_measured(drawn);
            let card = (!known).then(|| self.comment_card(id, measured.width, window, cx));
            Some((id, drawn, card.flatten()?))
        });
        for (id, drawn, card) in cards.collect::<Vec<_>>() {
            let height = card.height(window, cx);
            if let Some(comment) = self.comments.get_mut(id) {
                comment.state.measure(drawn, height);
            }
            self.measured = None;
        }
    }

    /// Takes the comments that are new, or on lines that changed. Shows what they suggest beside
    /// those lines, and starts coloring their code.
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
            comment.state.rewritten();
        }
    }

    /// `None` when the file doesn't have all of the lines.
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
        let Some(comment) = self.take_off(&[id]).pop() else {
            return;
        };
        let pending = comment.pending;
        let place = self.place_in_words(&comment);
        self.offer_back_noting(What::Deleted(vec![comment]), place, cx);
        if let (Some(reader), Some(pending)) = (&self.reader, pending) {
            (reader.forge).update(cx, |forge, cx| forge.delete(pending, cx));
        }
        cx.notify();
    }

    pub(super) fn comment_card(
        &self,
        id: CommentId,
        width: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<CommentCard> {
        let comment = self.comments.get(id)?;
        let on_file = comment.is_on_file();
        let open = comment.state.is_open();
        // Closed, its line leaves the time to the text.
        let said: Vec<_> = match on_file && open {
            true => comment.said_by(self.projects.read(cx).now()).collect(),
            false => comment.said().collect(),
        };
        let said = self.offer_changes(comment, said, cx);
        let card = CommentCard::new(("comment", id), said, width)
            .on_file(on_file)
            .open(open)
            .current(self.comment_list.chosen() == Some(id))
            .on_turn(view_callback_with(
                cx,
                move |this: &mut Self, part, _, cx| this.turn_part(id, part, cx),
            ));
        Some(match comment.status {
            Status::Unsent => self.own_card(comment, card, cx),
            Status::OnForge => self.thread_card(comment, card, window, cx),
        })
    }

    /// Adds what only a thread on GitHub has: its reply box, or else its Reply and Resolve buttons,
    /// and the reason if GitHub couldn't do one of those.
    fn thread_card(
        &self,
        comment: &Comment,
        card: CommentCard,
        window: &Window,
        cx: &Context<Self>,
    ) -> CommentCard {
        let id = comment.id;
        let turn = view_callback(cx, move |this: &mut Self, _, cx| this.turn_resolved(id, cx));
        let problem = match &comment.saving {
            Saving::Failed(failed) => Some(failed.why.clone()),
            _ => self.reply_problem(comment, cx),
        };
        let reply_box = self.reply_box(comment, window, cx);
        let reply_box = reply_box.filter(|_| self.shows_reply_box_in_card(comment));
        let offers = reply_box.is_none();
        let card = card
            .when_some(reply_box, CommentCard::reply_box)
            .when(offers && comment.can_reply(), |card| {
                card.on_reply(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.start_reply(id, window, cx)
                }))
            })
            .when_some(problem, CommentCard::problem)
            .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_thread(id, cx)
            }));
        match (comment.thread.resolved, offers && comment.can_resolve()) {
            (true, true) => card.resolved().on_reopen(turn),
            (true, false) => card.resolved(),
            (false, true) => card.on_resolve(turn),
            (false, false) => card,
        }
    }

    /// Says whether `comment` is where it should be, and offers what can be done with it.
    fn own_card(&self, comment: &Comment, card: CommentCard, cx: &Context<Self>) -> CommentCard {
        let id = comment.id;
        let card = match &comment.saving {
            Saving::Started { .. } => return card,
            Saving::Slow => return card.saving(),
            Saving::Saved | Saving::ReplySent { .. } => {
                card.when(self.subject.number().is_some(), CommentCard::not_sent)
            }
            Saving::Failed(failed) => {
                let card = card.problem(failed.why.clone());
                match failed.fix {
                    Some(fix) => card.on_fix(
                        fix.label(),
                        view_callback(cx, move |this: &mut Self, _, cx| this.fix(id, fix, cx)),
                    ),
                    None => card,
                }
            }
        };
        card.when(comment.is_one() && comment.target().is_some(), |card| {
            card.on_edit(view_callback(cx, move |this: &mut Self, window, cx| {
                this.edit_comment(id, window, cx)
            }))
        })
        .when(comment.is_one(), |card| {
            card.on_delete(view_callback(cx, move |this: &mut Self, _, cx| {
                this.delete_comment(id, cx)
            }))
        })
    }

    /// A point on its card, to put the pointer there.
    #[cfg(any(test, feature = "mocks"))]
    pub(super) fn on_card(&self, id: CommentId, window: &Window) -> Option<Point<Pixels>> {
        let mut rows = self.lines.rows.iter();
        let row = rows.position(|row| row.kind == RowKind::Comment(id))?;
        let down = self.geometry.top(row) - self.scroll_top();
        let inside = point(DiffRow::CONTENT_START + dp(4.), dp(12.));
        let inside = inside.map(|side| side.to_pixels(window.rem_size()));
        Some(self.bounds.get()?.origin + inside + point(Pixels::ZERO, down))
    }
}
