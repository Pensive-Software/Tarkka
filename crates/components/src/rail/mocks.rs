use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::{Rail, RailButton, RailItem};
use crate::IconName;

fn items(dimmed: &[usize]) -> Vec<RailItem> {
    [
        (IconName::Palette, "Appearance"),
        (IconName::Command, "Command palette"),
        (IconName::Bell, "Notices"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (icon, name))| RailItem {
        icon,
        name: name.into(),
        dimmed: dimmed.contains(&index),
    })
    .collect()
}

fn rail(selected: usize, hovered: Option<usize>, dimmed: &[usize], named: bool) -> AnyElement {
    div()
        .h(dp(240.))
        .child(
            Rail::new(items(dimmed), selected)
                .hovered(hovered)
                .named(named)
                .tools([
                    RailButton::new("file", IconName::FileCog, "Open settings.toml")
                        .named(named)
                        .into_any_element(),
                ]),
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("rail", "gallery", || {
            crate::Gallery::new("Rail")
                .section(
                    "States",
                    [
                        ("First selected", rail(0, None, &[], false)),
                        ("Hovering Notices", rail(1, Some(2), &[], false)),
                        ("Searching", rail(1, None, &[0, 2], false)),
                    ],
                )
                .section(
                    "Named",
                    [
                        ("First selected", rail(0, None, &[], true)),
                        ("Hovering Notices", rail(1, Some(2), &[], true)),
                    ],
                )
                .into_any_element()
        })
        .size(520., 680.),
    ]
}
