//! The outline around text that's being written.

use gpui::{AnyElement, App, Div, div, prelude::*};
use theme::{ActiveTheme, Dp, dp};

/// Around the text.
const PADDING: Dp = dp(7.);

/// `focused` is whether `input` has the keyboard.
pub(crate) fn text_area(input: AnyElement, focused: bool, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    div()
        .px_2()
        .py(PADDING)
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(match focused {
            true => colors.border_focus,
            false => colors.border,
        })
        .text_color(colors.text_strong)
        .child(input)
}
