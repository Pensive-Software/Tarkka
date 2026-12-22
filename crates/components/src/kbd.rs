//! A key or key combination, drawn as a keycap.

use gpui::{App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div};
use theme::{ActiveTheme, Typeset};

#[derive(IntoElement)]
pub struct Kbd {
    keys: SharedString,
    bright: bool,
}

impl Kbd {
    /// Keys as the user reads them, such as `Ctrl K` or `↑↓`.
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            bright: false,
        }
    }

    /// Easier to see, for keys worth learning from where they show.
    pub fn bright(mut self, bright: bool) -> Self {
        self.bright = bright;
        self
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let (border, text) = match self.bright {
            true => (colors.border_strong, colors.text),
            false => (colors.border_subtle, colors.text_faint),
        };
        div()
            .flex_none()
            .px_1p5()
            .rounded(density.radius_sm)
            .border_1()
            .border_color(border)
            .bg(colors.surface_raised)
            .text_color(text)
            .typeset(density.label)
            .whitespace_nowrap()
            .child(self.keys)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("kbd", "gallery", || {
            crate::Gallery::new("Kbd")
                .section(
                    "Keys",
                    [
                        "Tab",
                        "Enter",
                        "Ctrl K",
                        "Ctrl Shift O",
                        "↑↓",
                        "←→",
                        "Ctrl ,",
                    ]
                    .map(|keys| (keys, Kbd::new(keys).into_any_element())),
                )
                .section(
                    "Bright",
                    ["Space", "Shift Space", "?"]
                        .map(|keys| (keys, Kbd::new(keys).bright(true).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
