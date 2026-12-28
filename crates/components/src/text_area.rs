//! The box around a field where someone writes more than one line, such as a comment.

use gpui::{AnyElement, App, Div, div, prelude::*};
use theme::{ActiveTheme, Dp, dp};

const PADDING_ABOVE_AND_BELOW: Dp = dp(7.);

pub(crate) fn text_area(input: AnyElement, focused: bool, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    div()
        .px_2()
        .py(PADDING_ABOVE_AND_BELOW)
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(match focused {
            true => colors.border_focus,
            false => colors.border,
        })
        .text_color(colors.text_strong)
        .child(input)
}
