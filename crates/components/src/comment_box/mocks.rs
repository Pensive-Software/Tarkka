use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{Dp, dp};

use super::CommentBox;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Goes with what you send or copy.
    Local,
    /// Saved before it's sent.
    Private,
    /// Changed after it was saved.
    Editing,
    ToFile,
}

/// A box on a page this wide.
#[derive(IntoElement)]
struct Sample(Dp, Kind);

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
                .private(self.1 != Kind::Local)
                .editing(self.1 == Kind::Editing)
                .when(self.1 == Kind::ToFile, |it| {
                    it.to_file(
                        "GitHub only takes comments within 3 lines of a change. This one goes on \
                         the whole file, with lines 53-55 quoted in it.",
                    )
                })
                .on_grow(|_, _| {}, |_, _| {})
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
                        ("On several lines", Sample(dp(780.), Kind::Local)),
                        ("Saved before it's sent", Sample(dp(780.), Kind::Private)),
                        ("Editing a saved one", Sample(dp(780.), Kind::Editing)),
                        ("On a narrow page", Sample(dp(384.), Kind::Private)),
                        ("Far from a change", Sample(dp(780.), Kind::ToFile)),
                        ("The same on a narrow page", Sample(dp(384.), Kind::ToFile)),
                        ("On a narrower one", Sample(dp(270.), Kind::Private)),
                    ]
                    .map(|(label, sample)| (label, sample.into_any_element())),
                )
                .into_any_element()
        })
        .size(900., 1700.),
    ]
}
