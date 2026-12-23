//! The row over the page: what's being read, how much of it has been, and the way to every
//! comment.

use components::{Button, FadeText};
use gpui::{Context, IntoElement, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset, dp};

use super::ReadingView;
use crate::view_callback;

impl ReadingView {
    pub(super) fn title_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        // A list of its own says it over the files.
        let has_files = !self.files.is_empty();
        let read = (self.listed_beside && has_files).then(|| {
            let (read, files) = (self.read_in(0..self.files.len()), self.files.len());
            let text = match self.is_narrow(window) {
                true => format!("{read} of {files} read"),
                false => format!("{read} of {files} files read"),
            };
            div()
                .typeset(density.small)
                .text_color(colors.text_faint)
                .debug_selector(|| format!("files-read:{read}"))
                .child(text)
        });
        let about = (has_files || self.waiting() > 0).then(|| {
            let comments = Button::new("comments", format!("Comments {}", self.waiting()))
                .on_click(view_callback(cx, Self::toggle_comments));
            let about = div()
                .flex()
                .flex_grow(1.)
                .flex_shrink_0()
                .items_center()
                .gap_3()
                .children(read)
                .child(div().flex_1())
                .child(comments);
            self.arriving(about, "about-arriving")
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
                    .child(FadeText::new(self.subject.title(), |colors| {
                        colors.surface_app
                    })),
            )
            .children(about)
    }
}
