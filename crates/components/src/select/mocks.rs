use gpui::prelude::*;

use super::Select;
use crate::{IconName, Opened};

const FONTS: [&str; 4] = ["From the theme", "Inter", "Geist", "System UI"];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("select", "gallery", || {
            crate::Gallery::new("Select")
                .section(
                    "Values",
                    ["Edge bar", "Calm", "Tarkka Dark"]
                        .map(|value| (value, Select::new(value, value).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 200.),
        mock::Mock::component("select", "open", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with Inter hovered",
                    [(
                        "",
                        Select::new("font", FONTS[0])
                            .options(FONTS, Some(0))
                            .opened(Some(Opened::highlighting(Some(1))))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 360.),
        mock::Mock::component("select", "sections", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with a section",
                    [(
                        "",
                        Select::new("code-colors", "From the theme")
                            .options(
                                [
                                    "From the theme",
                                    "Tarkka Dark",
                                    "Tarkka Light",
                                    "Tarkka Paper",
                                ],
                                Some(0),
                            )
                            .sections(vec![(2, "Made for light themes".into())])
                            .opened(Some(Opened::highlighting(Some(1))))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 400.),
        mock::Mock::component("select", "actions", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with an action",
                    [(
                        "",
                        Select::new("theme", "Tarkka Dark")
                            .options(["Tarkka Dark", "Tarkka Light", "Tarkka Paper"], Some(0))
                            .actions(vec![(IconName::Copy, "Duplicate Tarkka Dark".into())])
                            .opened(Some(Opened::default()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 400.),
    ]
}
