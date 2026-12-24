use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{Dp, dp};

use super::CommentBox;

/// A box on a page this wide.
#[derive(IntoElement)]
struct Sample(Dp);

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text = div()
            .h(dp(22.) * CommentBox::ROWS as f32)
            .whitespace_normal()
            .child("Could this be a data class?");
        let width = self.0.to_pixels(window.rem_size());
        let keys = ["Esc", "Ctrl Enter"].map(|keys| Some(SharedString::from(keys)));
        let [cancel, add] = keys;
        div().w(self.0).child(
            CommentBox::new("3 lines, 53-55", text, width)
                .focused(true)
                .keys(cancel, add),
        )
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_box", "gallery", || {
            crate::Gallery::new("CommentBox")
                .section(
                    "Writing",
                    [
                        ("On several lines", Sample(dp(780.))),
                        ("On a narrow page", Sample(dp(384.))),
                        ("On a narrower one", Sample(dp(270.))),
                    ]
                    .map(|(label, sample)| (label, sample.into_any_element())),
                )
                .into_any_element()
        })
        .size(900., 700.),
    ]
}
