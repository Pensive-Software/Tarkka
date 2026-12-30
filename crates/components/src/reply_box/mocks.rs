use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{Dp, dp};

use super::ReplyBox;

#[derive(IntoElement)]
struct Sample {
    width: Dp,
    joins_review: bool,
    editing: bool,
}

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text = div()
            .h(dp(22.) * ReplyBox::ROWS as f32)
            .whitespace_normal()
            .child("Then the screen readers are covered, thanks.");
        let [cancel, add] = ["Esc", "Ctrl Enter"].map(|keys| Some(SharedString::from(keys)));
        ReplyBox::new(text)
            .width(self.width.to_pixels(window.rem_size()))
            .focused(true)
            .joins_review(self.joins_review)
            .editing(self.editing)
            .keys(cancel, add)
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("reply_box", "gallery", || {
            crate::Gallery::new("ReplyBox")
                .section(
                    "Writing",
                    [
                        ("With a review started", dp(600.), true, false),
                        ("With nothing unsent", dp(600.), false, false),
                        ("Editing one in the review", dp(600.), true, true),
                        ("On a narrow page", dp(300.), false, false),
                    ]
                    .map(|(label, width, joins_review, editing)| {
                        let sample = Sample {
                            width,
                            joins_review,
                            editing,
                        };
                        (label, sample.into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(700., 760.),
    ]
}
