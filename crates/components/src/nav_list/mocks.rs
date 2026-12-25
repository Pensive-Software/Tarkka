use std::ops::Range;

use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::{NavItem, NavList};

impl NavList {
    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }
}

fn list(selected: Option<usize>, hovered: Option<usize>) -> AnyElement {
    div()
        .w(dp(228.))
        .child(
            NavList::new("pages", ["Theme", "Size", "Fonts"].map(NavItem::new).into())
                .selected(selected)
                .hovered(hovered),
        )
        .into_any_element()
}

fn nested() -> AnyElement {
    div()
        .w(dp(228.))
        .child(
            NavList::new(
                "nested",
                vec![
                    NavItem::new("Theme"),
                    NavItem::new("Size"),
                    NavItem::new("Density").nested(),
                    NavItem::new("Zoom").nested(),
                    NavItem::new("Fonts"),
                ],
            )
            .selected(Some(3)),
        )
        .into_any_element()
}

fn results() -> AnyElement {
    let hit = |label: &str, matched: Range<usize>| NavItem {
        label: label.to_string().into(),
        matches: vec![matched],
        nested: true,
    };
    div()
        .w(dp(228.))
        .child(NavList::new(
            "results",
            vec![
                NavItem::new("Command palette › Tabs"),
                hit("Show tabs", 0..4),
                NavItem::new("Notices › Toasts"),
                hit("Toast duration", 0..5),
            ],
        ))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("nav_list", "gallery", || {
            crate::Gallery::new("NavList")
                .section(
                    "States",
                    [
                        ("Size selected", list(Some(1), None)),
                        ("Hovering Fonts", list(Some(0), Some(2))),
                        ("A nested row selected", nested()),
                        ("Search results", results()),
                    ],
                )
                .into_any_element()
        })
        .size(1040., 300.),
    ]
}
