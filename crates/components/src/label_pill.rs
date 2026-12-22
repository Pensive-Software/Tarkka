//! A label from a forge, in the color its repository gave it, lightened or darkened until it reads
//! on the theme.

use gpui::{App, Hsla, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset, dp, faded};

use crate::transition::mix;

#[derive(IntoElement)]
pub struct LabelPill {
    name: SharedString,
    color: Hsla,
    small: bool,
}

/// How a label's `color` shows as a mark or an outline on the theme.
pub fn label_color(color: Hsla, cx: &App) -> Hsla {
    toward_text(color, 0.3, cx)
}

/// `color` moved toward the theme's strongest text, keeping its hue.
fn toward_text(color: Hsla, amount: f32, cx: &App) -> Hsla {
    let strong = cx.theme().colors.text_strong;
    let target = Hsla {
        l: strong.l,
        ..color
    };
    mix(color, target, amount)
}

impl LabelPill {
    pub fn new(name: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            name: name.into(),
            color,
            small: false,
        }
    }

    /// As tall as a line of small text, to sit in one.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
}

impl RenderOnce for LabelPill {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let density = cx.density();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(match self.small {
                true => density.small.line_height,
                false => density.row_height - dp(8.),
            })
            .px_2()
            .rounded_full()
            .border_1()
            .border_color(toward_text(self.color, 0.2, cx))
            .bg(faded(self.color, 0.28))
            .typeset(density.label)
            .text_color(toward_text(self.color, 0.65, cx))
            .whitespace_nowrap()
            .child(self.name)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use theme::program_color;

    vec![
        mock::Mock::component("label_pill", "gallery", || {
            let pill = |name: &'static str, [red, green, blue]: [u8; 3]| {
                let pill = LabelPill::new(name, program_color(red, green, blue));
                (name, pill.into_any_element())
            };
            crate::Gallery::new("LabelPill")
                .section(
                    "Colors",
                    [
                        pill("Breaks kiosks", [198, 62, 48]),
                        pill("Quick win", [28, 140, 84]),
                        pill("From a harbor", [18, 126, 150]),
                        pill("Design", [124, 80, 214]),
                        pill("Pale", [222, 236, 178]),
                        pill("Black", [0, 0, 0]),
                    ],
                )
                .into_any_element()
        })
        .size(800., 180.),
    ]
}
