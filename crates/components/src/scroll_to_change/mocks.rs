use gpui::{div, prelude::*};
use theme::dp;

use super::ScrollToChange;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("scroll_to_change", "gallery", || {
            let control =
                || crate::SegmentedControl::new("line-numbers", ["Off", "New file", "Both"], 1);
            crate::Gallery::new("ScrollToChange")
                .section(
                    "States",
                    [("Resting or away", false), ("Armed", true)].map(|(label, armed)| {
                        (
                            label,
                            div()
                                .pl(dp(150.))
                                .child(ScrollToChange::new(label, control()).armed(armed))
                                .into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(960., 200.),
    ]
}
