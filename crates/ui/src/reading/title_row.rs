//! The row over the page: what's being read, how much of it has been, and the way to every
//! comment.

use components::{Button, FadeText};
use gpui::{Context, IntoElement, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset, dp};

use super::{ReadingView, room::Room};
use crate::view_callback;

impl ReadingView {
    pub(super) fn title_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let shown = self.is_loaded() && !self.files.is_empty();
        // A list of its own says it over the files.
        let read = (shown && self.listed_beside).then(|| {
            let (read, files) = (self.read_in(0..self.files.len()), self.files.len());
            let text = match self.room(window) {
                Room::Plenty => format!("{read} of {files} files read"),
                _ => format!("{read} of {files} read"),
            };
            let text = div()
                .flex_none()
                .typeset(density.small)
                .text_color(colors.text_faint)
                .child(text);
            self.arriving(text, "read-arriving")
        });
        let comments = shown.then(|| {
            let button = Button::new("comments", format!("Comments {}", self.waiting()))
                .on_click(view_callback(cx, Self::toggle_comments));
            self.arriving(div().child(button), "comments-arriving")
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(density.row_height + dp(10.))
            .pl(density.row_padding)
            .pr_2()
            .typeset(density.body)
            .text_color(colors.text_muted)
            .child(
                div()
                    .min_w_0()
                    .child(FadeText::new(self.subject.title()).background(|c| c.surface_app)),
            )
            .children(read)
            .child(div().flex_1())
            .children(comments)
    }
}
