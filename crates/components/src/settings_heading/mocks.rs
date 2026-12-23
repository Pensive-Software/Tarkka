use gpui::{IntoElement, ParentElement, Styled, div};
use theme::dp;

use super::{CardLabel, CategoryHeading, PageHeading};
use crate::IconName;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("settings_heading", "gallery", || {
            div()
                .px_6()
                .w(dp(640.))
                .child(CategoryHeading::new(
                    IconName::Palette,
                    "Appearance",
                    "The theme, the size of everything, and fonts",
                ))
                .child(PageHeading::new("Theme").first())
                .child(CardLabel::new("java-next settings"))
                .child(PageHeading::new("Size"))
                .child(
                    CategoryHeading::new(IconName::Bell, "Notices", "Toasts and the badge")
                        .compact(),
                )
                .into_any_element()
        })
        .size(640., 300.),
    ]
}
