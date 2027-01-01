use gpui::prelude::*;
use strum::{IntoStaticStr, VariantArray};

use super::{Button, ButtonStyle};
use crate::IconName;

impl Button {
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
}

#[derive(Clone, Copy, VariantArray, IntoStaticStr)]
enum Shape {
    Plain,
    Shortcut,
    Icon,
    Small,
    Disabled,
    Busy,
    Succeeded,
    Failed,
    Hinted,
    Done,
    Counted,
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("button", "gallery", || {
            crate::Gallery::new("Button")
                .matrix(
                    "Styles",
                    ButtonStyle::VARIANTS,
                    Shape::VARIANTS,
                    |style, shape| {
                        // Each its own, so no two share an animation's state.
                        let id = format!("{}-{}", <&str>::from(style), <&str>::from(shape));
                        let new = |label: &'static str| Button::new(id.clone(), label);
                        let button = new("Commit 3 files").style(style);
                        match shape {
                            Shape::Plain => button,
                            Shape::Shortcut => button.shortcut("Ctrl Enter"),
                            Shape::Icon => new("2").style(style).icon(IconName::ArrowUpFromLine),
                            Shape::Small => new("2")
                                .style(style)
                                .icon(IconName::ArrowUpFromLine)
                                .small(),
                            Shape::Disabled => new("Nothing staged").style(style).disabled(true),
                            Shape::Busy => new("Committing…").style(style).busy(true),
                            Shape::Succeeded => new("Pushed")
                                .style(style)
                                .icon(IconName::ArrowUpFromLine)
                                .outcome(crate::Tone::Success),
                            Shape::Failed => new("Couldn't push")
                                .style(style)
                                .icon(IconName::ArrowUpFromLine)
                                .outcome(crate::Tone::Error),
                            Shape::Hinted => new("Nothing staged")
                                .style(style)
                                .outcome(crate::Tone::Warning),
                            Shape::Done => button.icon(IconName::Copy).done("Copied", true),
                            Shape::Counted => new("Submit review")
                                .style(style)
                                .icon(IconName::Send)
                                .count(Some(2)),
                        }
                        .into_any_element()
                    },
                )
                .into_any_element()
        })
        .size(2448., 464.),
    ]
}
