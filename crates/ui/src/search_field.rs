//! The outlined field that filters the list under it, with the keys that reach it.

use components::{Icon, IconName, Kbd};
use gpui::{App, Div, Entity, Focusable, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset};

use crate::text_input::TextInput;

/// `input` in its outline, with `keys` at the end of it.
pub(crate) fn search_field(
    input: &Entity<TextInput>,
    keys: Option<SharedString>,
    window: &Window,
    cx: &App,
) -> Div {
    let colors = &cx.theme().colors;
    let density = cx.density();
    let focused = input.focus_handle(cx).is_focused(window);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(density.row_height)
        .px_2()
        .rounded(density.radius_md)
        .border_1()
        .border_color(if focused {
            colors.border_focus
        } else {
            colors.border
        })
        .bg(colors.surface_app)
        .typeset(density.body)
        .child(
            Icon::new(IconName::Search)
                .size(IconSize::Medium)
                .color(colors.text_faint),
        )
        .child(div().flex_1().min_w_0().child(input.clone()))
        .children(keys.map(Kbd::new))
}
