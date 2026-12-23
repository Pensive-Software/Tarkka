use gpui::prelude::*;

use super::ButtonGroup;
use crate::{Button, ButtonStyle, IconName};

/// The fold's buttons in the editor, which reveal folded lines.
fn fold(style: ButtonStyle, hovered: Option<usize>) -> gpui::AnyElement {
    let buttons = [
        (IconName::ArrowDown, "20"),
        (IconName::ArrowUp, "20"),
        (IconName::ChevronsUpDown, "All"),
    ];
    ButtonGroup::new(
        buttons
            .into_iter()
            .enumerate()
            .map(|(index, (icon, label))| {
                Button::new(index, label)
                    .style(style)
                    .icon(icon)
                    .small()
                    .hovered(hovered == Some(index))
            }),
    )
    .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("button_group", "gallery", || {
            crate::Gallery::new("ButtonGroup")
                .section(
                    "Styles",
                    [ButtonStyle::Secondary, ButtonStyle::Tinted]
                        .map(|style| (<&str>::from(style), fold(style, None))),
                )
                .section(
                    "Hovered",
                    [("First", 0), ("Middle", 1), ("Last", 2)]
                        .map(|(label, index)| (label, fold(ButtonStyle::Tinted, Some(index)))),
                )
                .section(
                    "One button",
                    [(
                        "Rounded on both ends",
                        ButtonGroup::new([Button::new("all", "All")
                            .style(ButtonStyle::Tinted)
                            .icon(IconName::ChevronsUpDown)
                            .small()])
                        .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(640., 420.),
    ]
}
