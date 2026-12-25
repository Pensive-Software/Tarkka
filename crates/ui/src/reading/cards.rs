//! The comments under the code they're on: each one's card, and opening, coloring or deleting it.

use components::{CommentCard, Part};
use gpui::{App, Context, Pixels, Window, prelude::*};
use model::DiffLine;

use super::{
    ReadingView,
    comments::{Coloring, Comment, CommentId, Status},
    dropped::What,
    lines::RowKind,
    picking::Pick,
};
use crate::{view_callback, view_callback_with, written::Replaced};

impl ReadingView {
    pub(super) fn toggle_thread(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.toggle();
        }
        cx.notify();
    }

    pub(super) fn turn_part(&mut self, id: CommentId, part: (usize, Part), cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.turn(part);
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
            let height = self.comments.get(id)?.height;
            let known = height.is_some_and(|(from, _)| from == measured);
            let card = (!known).then(|| self.comment_card(id, measured.width, cx));
            Some((id, card.flatten()?))
        });
        for (id, card) in cards.collect::<Vec<_>>() {
            let height = card.height(window, cx);
            if let Some(comment) = self.comments.get_mut(id) {
                comment.height = Some((measured, height));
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
            comment.height = None;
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
        let Some(comment) = self.comments.remove(id).map(Box::new) else {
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
        Some(match comment.status {
            Status::Unsent => card
                .changeable(
                    view_callback(cx, move |this: &mut Self, window, cx| {
                        this.edit_comment(id, window, cx)
                    }),
                    view_callback(cx, move |this: &mut Self, _, cx| {
                        this.delete_comment(id, cx)
                    }),
                )
                .when(self.subject.number().is_some(), CommentCard::not_sent),
            Status::OnForge => card.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_thread(id, cx)
            })),
        })
    }
}
