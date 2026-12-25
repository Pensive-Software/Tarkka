use gpui::{div, prelude::*};
use theme::dp;

use super::SegmentedControl;
use crate::IconName;

impl SegmentedControl {
    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("segmented_control", "gallery", || {
            const OPTIONS: [&str; 3] = ["Off", "New file", "Both"];
            crate::Gallery::new("SegmentedControl")
                .section(
                    "Selected",
                    OPTIONS.iter().enumerate().map(|(index, &label)| {
                        (
                            label,
                            SegmentedControl::new(label, OPTIONS, index).into_any_element(),
                        )
                    }),
                )
                .section(
                    "Hovered",
                    [("Another option", 2), ("The selection", 1)].map(|(label, hovered)| {
                        (
                            label,
                            SegmentedControl::new(label, OPTIONS, 1)
                                .hovered(Some(hovered))
                                .into_any_element(),
                        )
                    }),
                )
                .section(
                    "Compact",
                    [("Tab strip", 0)].map(|(label, index)| {
                        (
                            label,
                            SegmentedControl::new(label, ["All", "Active", "Commands"], index)
                                .compact()
                                .into_any_element(),
                        )
                    }),
                )
                .section(
                    "Filling its container",
                    [("A settings scope", 1)].map(|(label, index)| {
                        let control =
                            SegmentedControl::new(label, ["Everywhere", "tarkka"], index).fill();
                        (label, div().w(dp(240.)).child(control).into_any_element())
                    }),
                )
                .section(
                    "A notice",
                    [("No choice to make", "For tarkka only")].map(|(label, text)| {
                        let notice = SegmentedControl::notice(label, IconName::FolderGit2, text);
                        (label, div().w(dp(240.)).child(notice).into_any_element())
                    }),
                )
                .section(
                    "Icons",
                    [("Flat", 0), ("Tree", 1)].map(|(label, index)| {
                        let icons = [IconName::List, IconName::ListTree];
                        (
                            label,
                            SegmentedControl::icons(label, icons, index).into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(640., 720.),
    ]
}
