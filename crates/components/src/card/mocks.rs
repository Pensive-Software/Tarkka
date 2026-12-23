use gpui::{div, prelude::*};
use theme::dp;

use super::Card;

fn line(text: &'static str) -> impl IntoElement {
    div().px_3().py_2p5().child(text)
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("card", "gallery", || {
            crate::Gallery::new("Card")
                .section(
                    "Rows",
                    [
                        (
                            "One row",
                            div()
                                .w(dp(280.))
                                .child(Card::new("one").rows([line("Theme")]))
                                .into_any_element(),
                        ),
                        (
                            "Hovering the second",
                            div()
                                .w(dp(280.))
                                .child(
                                    Card::new("three")
                                        .rows([line("Tabs"), line("Starting tab"), line("Opacity")])
                                        .hovered(Some(1)),
                                )
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(700., 260.),
    ]
}
