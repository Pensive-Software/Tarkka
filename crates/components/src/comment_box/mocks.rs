use gpui::{div, prelude::*};
use theme::dp;

use super::CommentBox;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_box", "gallery", || {
            let sample =
                |text: &'static str| div().h(dp(22.) * CommentBox::ROWS as f32).child(text);
            crate::Gallery::new("CommentBox")
                .section(
                    "Writing",
                    [(
                        "On several lines",
                        CommentBox::new("3 lines, 53-55", sample("Could this be a data class?"))
                            .focused(true)
                            .keys(Some("Esc".into()), Some("Ctrl Enter".into()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(900., 300.),
    ]
}
