//! The row over the page: what's being read, and the way to every comment.

use components::{Button, FadeText};
use gpui::{Context, IntoElement, div, prelude::*};
use theme::{ActiveTheme, Typeset, dp};

use super::ReadingView;
use crate::view_callback;

impl ReadingView {
    pub(super) fn title_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let about = (!self.files.is_empty() || self.waiting() > 0).then(|| {
            let comments = Button::new("comments", format!("Comments {}", self.waiting()))
                .on_click(view_callback(cx, Self::toggle_comments));
            self.arriving(
                div().flex_none().ml_auto().child(comments),
                "about-arriving",
            )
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
