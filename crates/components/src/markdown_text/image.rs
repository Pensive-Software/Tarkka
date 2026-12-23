//! An image in markdown, named by what it says it shows.

use gpui::{App, ElementId, SharedString, div, prelude::*};
use theme::{ActiveTheme, IconSize, dp};

use crate::{FadeText, Icon, IconName, OnClick as _, callback};

/// A box that says what an image shows and opens it when clicked.
pub(super) fn named(
    id: ElementId,
    alt: &str,
    address: Option<String>,
    cx: &App,
) -> impl IntoElement + use<> {
    let colors = &cx.theme().colors;
    let muted = colors.text_muted;
    let bright = colors.control_outline;
    let alt = SharedString::from(image_name(alt).to_string());
    div()
        .id(id)
        .flex()
        .self_start()
        .items_center()
        .gap_2()
        .max_w_full()
        .h(dp(36.))
        .px_3()
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface_panel)
        .text_color(muted)
        .when(address.is_some(), |image| {
            image.hover(|image| image.border_color(bright))
        })
        .on_click_callback(
            address.map(|address| callback(move |_, cx: &mut App| cx.open_url(&address))),
        )
        .child(
            Icon::new(IconName::FileImage)
                .size(IconSize::Medium)
                .color(muted),
        )
        .child(FadeText::new(alt).background(|colors| colors.surface_panel))
}

/// What to call an image that says it shows `alt`.
pub(crate) fn image_name(alt: &str) -> &str {
    match alt.trim() {
        "" => "Image",
        alt => alt,
    }
}
