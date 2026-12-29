//! Draws the rows of the list of comments, and scrolls it to show the open one.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use components::{CommentRow, CommentTitle, draw_again};
use gpui::{AnyElement, Context, Div, Pixels, Window, canvas, div, prelude::*};
use model::ReviewPlace;
use theme::{Density, dp};

use super::{
    super::{
        ReadingView,
        comments::{Comment, CommentId, Status},
        geometry::Geometry,
        noted_bounds,
        saving::Saving,
        snippet::numbers,
    },
    CommentsList, Reveal,
};
use crate::{file_icon::file_icon, view_callback, view_callback_with};

const REVEAL: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// Over the comments on the same file as the one with this id, this many.
    Title(CommentId, usize),
    Comment {
        id: CommentId,
        stripe: bool,
    },
    Resolved(usize),
}

impl CommentsList {
    pub(super) fn heights(&self, items: &[Item], density: &Density, rem: Pixels) -> Geometry {
        let row = (density.body.line_height + dp(16.)).to_pixels(rem);
        let title = (density.row_height + dp(14.)).to_pixels(rem);
        Geometry::new(items.iter().map(|item| match item {
            Item::Title(..) | Item::Resolved(_) => title,
            Item::Comment { id, .. } => match self.open_height.get() {
                Some((open, height)) if open == *id && self.chosen == Some(open) => height,
                _ => row,
            },
        }))
    }
}

impl ReadingView {
    pub(super) fn items(&self) -> Vec<Item> {
        let listed = self.listed();
        let (resolved, waiting): (Vec<_>, Vec<_>) = listed
            .into_iter()
            .partition(|comment| comment.is_folded_away());
        let rows = |comments: &[&Comment]| -> Vec<Item> {
            let rows = comments.iter().enumerate().map(|(index, comment)| {
                let (id, stripe) = (comment.id, index % 2 == 1);
                Item::Comment { id, stripe }
            });
            rows.collect()
        };
        let mut items = Vec::new();
        for file in waiting.chunk_by(|a, b| a.thread.path == b.thread.path) {
            items.push(Item::Title(file[0].id, file.len()));
            items.extend(rows(file));
        }
        if self.lists_sent() {
            let count = self.comments.folded_away().count();
            items.extend((count > 0).then_some(Item::Resolved(count)));
        }
        items.extend(rows(&resolved));
        items
    }

    /// Draws only the rows that are on screen, with empty space in place of the others. With
    /// `sticky_titles`, the title of a file stays at the top while its comments scroll under it,
    /// until the next file's title pushes it out.
    pub(super) fn comment_rows_list(
        &mut self,
        items: &[Item],
        geometry: &Geometry,
        sticky_titles: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.reveal_comment(items, geometry, window, cx);
        let scroll = self.comment_list.scroll();
        let top = (-scroll.handle().offset().y).max(Pixels::ZERO);
        let page = self.comment_list.bounds.get();
        let page = page.map_or(Pixels::ZERO, |bounds| bounds.size.height);
        let shown = geometry.row_at(top)..geometry.row_at(top + page) + 1;
        let rows: Vec<_> = shown
            .clone()
            .map(|row| self.item(items[row], window, cx))
            .collect();
        let is_title = |item: &Item| !matches!(item, Item::Comment { .. });
        let over = items[..=shown.start]
            .iter()
            .rposition(is_title)
            .filter(|&row| sticky_titles && top > geometry.top(row))
            .map(|row| {
                let height = geometry.bottom(row) - geometry.top(row);
                let next = items[row + 1..].iter().position(is_title);
                let pushed = next.map_or(Pixels::ZERO, |next| {
                    (geometry.top(row + 1 + next) - top - height).min(Pixels::ZERO)
                });
                div()
                    .absolute()
                    .top(pushed)
                    .left_0()
                    .right_0()
                    .occlude()
                    .child(self.item(items[row], window, cx))
            });
        div()
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .child(
                scroll
                    .scrolls(div().id("comment-list"), cx)
                    .size_full()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .child(div().flex_none().h(geometry.top(shown.start)))
                            .children(rows)
                            .child(
                                div()
                                    .flex_none()
                                    .h(geometry.height() - geometry.top(shown.end)),
                            ),
                    ),
            )
            .child(noted_bounds(&self.comment_list.bounds))
            .children(over)
    }

    /// Scrolls to the part of the open comment that's in [`Reveal`], as soon as its height is known.
    fn reveal_comment(
        &mut self,
        items: &[Item],
        geometry: &Geometry,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.comment_list;
        let Some(open) = list.chosen.filter(|_| list.reveal != Reveal::Nothing) else {
            return;
        };
        let row = items
            .iter()
            .position(|item| matches!(item, Item::Comment { id, .. } if *id == open));
        let (Some(row), Some(page)) = (row, list.bounds.get()) else {
            return;
        };
        let page = page.size.height;
        let scroll = list.scroll();
        let scrolled = -scroll.handle().offset().y;
        let title = geometry.bottom(0);
        let (top, bottom) = (geometry.top(row) - title, geometry.bottom(row));
        let height = list.open_height.get().filter(|(id, _)| *id == open);
        let Some((_, height)) = height else {
            // It's drawn, and so measured, only when some of it shows.
            if top < scrolled || geometry.top(row) >= scrolled + page {
                scroll.handle().set_offset(gpui::point(Pixels::ZERO, -top));
            }
            return;
        };
        let to = scrolled.max(bottom - page);
        let to = match list.reveal {
            // The comment hasn't been drawn with what's being added to it yet.
            Reveal::End { height_before } if height_before == Some(height) => return,
            Reveal::End { .. } => to,
            // A comment that's taller than the list shows its start.
            _ => to.min(top),
        };
        list.reveal = Reveal::Nothing;
        if to == scrolled {
            return;
        }
        if cx.reduce_motion() {
            scroll.stop();
            scroll.handle().set_offset(gpui::point(Pixels::ZERO, -to));
        } else {
            scroll.glide_to(-to, REVEAL, window, cx);
        }
    }

    fn item(&self, item: Item, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Title(id, count) => {
                let path = self.comments.get(id).map(|comment| &comment.thread.path);
                let icon = file_icon(
                    path.map_or(Path::new(""), PathBuf::as_path),
                    &self.projects,
                    cx,
                );
                let part = |part: Option<&std::ffi::OsStr>| {
                    part.unwrap_or_default().to_string_lossy().into_owned()
                };
                let name = part(path.and_then(|path| path.file_name()));
                let folder = part(path.and_then(|path| Some(path.parent()?.as_os_str())));
                CommentTitle::file(icon, name, folder, count).into_any_element()
            }
            Item::Resolved(count) => {
                let open = self.comment_list.resolved_open;
                let toggle = view_callback(cx, |this: &mut Self, _, cx| this.show_resolved(cx));
                CommentTitle::resolved(count, open, toggle).into_any_element()
            }
            Item::Comment { id, stripe } => self
                .comment_row(id, stripe, window, cx)
                .map_or_else(|| div().into_any_element(), IntoElement::into_any_element),
        }
    }

    fn comment_row(
        &self,
        id: CommentId,
        stripe: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let comment = self.comments.get(id)?;
        let open = self.comment_list.chosen == Some(id);
        let place = match comment.thread.place {
            ReviewPlace::File => "File".to_string(),
            ReviewPlace::Outdated(_) => "Old code".to_string(),
            ReviewPlace::Lines { .. } => self
                .comment_rows(comment)
                .and_then(|rows| numbers(&self.lines, rows))
                .unwrap_or_else(|| "Removed".into()),
        };
        let width = self.comments_width(window)?;
        let problem = match &comment.saving {
            Saving::Failed(failed) => Some(failed.why.clone()),
            _ => self.reply_problem(comment, cx),
        };
        let said = self.offer_changes(comment, comment.said(), cx);
        let row = CommentRow::new(("listed-comment", id), said, place, width)
            .named(comment.status == Status::OnForge)
            .included(comment.included)
            .stripe(stripe)
            .resolved(comment.thread.resolved && comment.stays)
            .when_some(problem, CommentRow::problem)
            .on_turn(view_callback_with(
                cx,
                move |this: &mut Self, part, _, cx| this.turn_part(id, part, cx),
            ))
            .on_include(view_callback(cx, move |this: &mut Self, _, cx| {
                this.include(id, cx)
            }))
            .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                this.choose_comment((!open).then_some(id), window, cx);
                window.focus(&this.focus_handle, cx);
            }));
        let row = match open {
            true => {
                let width = CommentRow::detail_width(width, window);
                row.open(self.comment_detail(comment, width, window, cx))
            }
            false => row,
        };
        Some(
            div()
                .relative()
                .flex_none()
                .child(row)
                .children(open.then(|| self.noted_height(id))),
        )
    }

    /// Draws the list again when the open comment's height changed.
    fn noted_height(&self, id: CommentId) -> impl IntoElement + use<> {
        let height = self.comment_list.open_height.clone();
        canvas(
            move |bounds, window, _| {
                let drawn = Some((id, bounds.size.height));
                if height.replace(drawn) != drawn {
                    draw_again(window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}
