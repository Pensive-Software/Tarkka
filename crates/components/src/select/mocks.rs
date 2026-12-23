use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::Select;
use crate::{IconName, Opened};

const FONTS: [&str; 4] = ["From the theme", "Inter", "Geist", "System UI"];
const CODE_COLORS: [&str; 4] = [
    "From the theme",
    "Tarkka Dark",
    "Tarkka Light",
    "Tarkka Paper",
];
const THEMES: [&str; 3] = ["Tarkka Dark", "Tarkka Light", "Tarkka Paper"];

/// `select` with room for its menu, which hangs under it.
fn open(select: Select) -> AnyElement {
    div()
        .w(dp(240.))
        .h(dp(194.))
        .flex()
        .items_start()
        .child(select)
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("select", "gallery", || {
            crate::Gallery::new("Select")
                .section(
                    "States",
                    [
                        (
                            "Closed",
                            Select::new("closed", "Edge bar").into_any_element(),
                        ),
                        (
                            "Open, with Inter hovered",
                            open(
                                Select::new("font", FONTS[0])
                                    .options(FONTS, Some(0))
                                    .opened(Some(Opened::highlighting(Some(1)))),
                            ),
                        ),
                    ],
                )
                .section(
                    "Menus",
                    [
                        (
                            "With a section",
                            open(
                                Select::new("code-colors", CODE_COLORS[0])
                                    .options(CODE_COLORS, Some(0))
                                    .sections(vec![(2, "Made for light themes".into())])
                                    .opened(Some(Opened::default())),
                            ),
                        ),
                        (
                            "With an action",
                            open(
                                Select::new("theme", THEMES[0])
                                    .options(THEMES, Some(0))
                                    .actions(vec![(IconName::Copy, "Duplicate Tarkka Dark".into())])
                                    .opened(Some(Opened::default())),
                            ),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 640.),
    ]
}
