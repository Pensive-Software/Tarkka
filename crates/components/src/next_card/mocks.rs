use gpui::{div, prelude::*};
use theme::dp;

use super::NextCard;
use crate::IconName;

impl NextCard {
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
}

fn card(hovered: bool) -> gpui::AnyElement {
    div()
        .w(dp(560.))
        .child(
            NextCard::new(
                "next",
                IconName::Command,
                "Command palette",
                "What Ctrl K opens on, and how it sits over a window",
            )
            .hovered(hovered),
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("next_card", "gallery", || {
            crate::Gallery::new("NextCard")
                .section(
                    "States",
                    [("Resting", card(false)), ("Hovered", card(true))],
                )
                .into_any_element()
        })
        .size(640., 360.),
    ]
}
