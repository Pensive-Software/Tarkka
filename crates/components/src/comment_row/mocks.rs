use gpui::{App, Window, div, prelude::*};
use theme::{Dp, dp};

use super::CommentRow;
use crate::{CommentTitle, FileIcon, comment_card::said};

#[derive(IntoElement)]
struct List;

impl RenderOnce for List {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        const WIDTH: Dp = dp(560.);
        let width = WIDTH.to_pixels(window.rem_size());
        let long = || {
            said(&[
                (
                    "mira",
                    "Does a hold *ever* get cleared on its own? It looks like `holds` only grows, which the office would notice by noon.",
                ),
                ("jonas", "The keeper drops it when the boat leaves."),
            ])
        };
        let row =
            |id: &'static str, said, place: &'static str| CommentRow::new(id, said, place, width);
        div()
            .w(WIDTH)
            .child(CommentTitle::file(
                FileIcon::file("hold.rs", "rust"),
                "hold.rs",
                "crates/ferry/src/holds",
                5,
            ))
            .child(row("closed", long(), "53-55"))
            .child(
                row(
                    "striped",
                    said(&[("jonas", "Nothing reads this yet.")]),
                    "60",
                )
                .stripe(true)
                .included(false),
            )
            .child(row("open", long(), "78").open("The code and its buttons go here"))
            .child(row(
                "suggestion",
                said(&[("mira", "```suggestion\nlet pier = hold.pier;\n```")]),
                "81",
            ))
            .child(
                row("yours", said(&[("You", "Say **which** pier.")]), "90")
                    .named(false)
                    .stripe(true),
            )
            .child(CommentTitle::resolved(2, false, |_, _| {}))
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_row", "gallery", || {
            crate::Gallery::new("CommentRow")
                .section(
                    "A list",
                    [(
                        "A file's title, a row, one left out, an open one, a suggestion, your own and the resolved ones",
                        List.into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(700., 560.),
    ]
}
