use gpui::{div, prelude::*};
use theme::dp;

use super::SettingRow;
use crate::{Card, SegmentedControl, Select, Toggle};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("setting_row", "gallery", || {
            div()
                .p_6()
                .w(dp(640.))
                .child(
                    Card::new("rows").rows([
                        SettingRow::new(
                            "theme",
                            "Theme",
                            "The colors, and the fonts unless they're set below",
                            Select::new("theme-select", "nord"),
                        )
                        .note(Some("Saved in".into()))
                        .link(
                            "~/.config/tarkka/themes/nord.toml",
                            "Click to open in Files",
                            |_, _| {},
                        )
                        .into_any_element(),
                        SettingRow::new(
                            "density",
                            "Density",
                            "Calm has larger text and taller rows",
                            SegmentedControl::new("density-control", ["Calm", "Dense"], Some(1)),
                        )
                        .tag(Some("tarkka".into()))
                        .changed_from(Some("Calm".into()))
                        .on_reset(|_, _| {})
                        .into_any_element(),
                        SettingRow::new(
                            "tabs",
                            "Show tabs",
                            "All, Active and Commands in the search field",
                            Toggle::new("tabs-toggle", true),
                        )
                        .matches(std::iter::once(0..4).collect())
                        .into_any_element(),
                        SettingRow::new(
                            "code-colors",
                            "Code colors",
                            "Syntax colors from another theme. Follows Theme until it's set",
                            Select::new("code-colors-select", "Tarkka Light"),
                        )
                        .warning(Some(
                            "Made for light themes, so contrast might be harmed".into(),
                        ))
                        .changed_from(Some("From the theme".into()))
                        .on_reset(|_, _| {})
                        .into_any_element(),
                    ]),
                )
                .into_any_element()
        })
        .size(640., 350.),
        mock::Mock::component("setting_row", "narrow", || {
            div()
                .p_6()
                .w(dp(400.))
                .child(
                    Card::new("rows").rows([
                        SettingRow::new(
                            "tabs",
                            "Tabs",
                            "Preview reuses one tab until you edit or double-click it",
                            SegmentedControl::new(
                                "tabs-control",
                                ["Per file", "Preview", "Off"],
                                Some(0),
                            ),
                        )
                        .into_any_element(),
                        SettingRow::new(
                            "path-row",
                            "Path row",
                            "Shows the file's folders under the tabs. Always on while tabs are off",
                            Toggle::new("path-row-toggle", true),
                        )
                        .into_any_element(),
                    ]),
                )
                .into_any_element()
        })
        .size(400., 240.),
    ]
}
