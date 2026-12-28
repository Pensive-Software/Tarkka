use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{Dp, dp};

use super::ReplyBox;

/// One in a space this wide, and whether it waits for a review.
#[derive(IntoElement)]
struct Sample(Dp, bool);

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text = div()
            .h(dp(22.) * ReplyBox::ROWS as f32)
            .whitespace_normal()
            .child("Then the screen readers are covered, thanks.");
        let [cancel, add] = ["Esc", "Ctrl Enter"].map(|keys| Some(SharedString::from(keys)));
        ReplyBox::new(text)
            .width(self.0.to_pixels(window.rem_size()))
            .focused(true)
            .waits(self.1)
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
                        ("With a review started", Sample(dp(600.), true)),
                        ("With nothing unsent", Sample(dp(600.), false)),
                        ("On a narrow page", Sample(dp(300.), false)),
                    ]
                    .map(|(label, sample)| (label, sample.into_any_element())),
                )
                .into_any_element()
        })
        .size(700., 580.),
    ]
}
