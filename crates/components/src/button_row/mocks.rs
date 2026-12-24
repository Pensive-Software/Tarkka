use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, dp};

use super::ButtonRow;
use crate::Button;

/// The same buttons in a row this wide.
#[derive(IntoElement)]
struct Sample(Dp);

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = self.0.to_pixels(window.rem_size());
        let start = [
            Button::new("copy", "Copy as prompt"),
            Button::new("go", "Go to line").shortcut("Enter"),
        ];
        let end = [
            Button::new("edit", "Edit"),
            Button::new("delete", "Delete").shortcut("Del"),
        ];
        div()
            .border_1()
            .border_color(cx.theme().colors.border_subtle)
            .child(ButtonRow::new(width, start, end).note("Sent to nobody yet"))
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("button_row", "gallery", || {
            let sample = |label, width| (label, Sample(width).into_any_element());
            crate::Gallery::new("ButtonRow")
                .section("With room for all of it", [sample("620 wide", dp(620.))])
                .section(
                    "With less and less",
                    [
                        sample("No room for the note", dp(480.)),
                        sample("Nor for shortcuts", dp(390.)),
                        sample("Nor for one line", dp(250.)),
                        sample("Nor for either end", dp(130.)),
                    ],
                )
                .into_any_element()
        })
        .size(960., 460.),
    ]
}
