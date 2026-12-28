//! The message of an error, in the code font.

use gpui::{App, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*};
use markdown::Text;
use theme::{ActiveTheme, Typeset};

use crate::prose::Prose;

/// Takes its color from what it's in.
#[derive(IntoElement)]
pub(crate) struct ErrorText(pub SharedString);

impl RenderOnce for ErrorText {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .font_family(cx.theme().fonts.code.clone())
            .typeset(cx.density().label)
            .font_weight(FontWeight::NORMAL)
            .child(Prose::new("error", Text::with_code(&self.0)))
    }
}
