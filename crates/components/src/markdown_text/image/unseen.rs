//! The box in the place of an image that isn't there, with as much of an icon, its name and a spinner as
//! there's room for.

use gpui::{
    AnyElement, App, ElementId, Pixels, SharedString, Size, Window, canvas, div, prelude::*,
};
use markdown::Image;
use theme::{ActiveTheme, Dp, IconSize, dp};

use super::image_name;
use crate::{
    FadeText, Icon, IconName, Spinner, child_id,
    fade_text::{Edge, paint_fade},
    height_at,
};

/// The least room for the spinner over the name, for the name on one line, and for only the icon.
const ROOMY: (Dp, Dp) = (dp(160.), dp(96.));
const ONE_LINE: (Dp, Dp) = (dp(96.), dp(28.));
const ICON_ONLY: (Dp, Dp) = (dp(22.), dp(22.));
/// The spinner of a roomy box. Smaller ones have one as large as their icon.
const SPINNER: Dp = dp(22.);
/// The line around the box included.
const PADDING: Dp = dp(13.);
const GAP: Dp = dp(8.);
/// How wide a name gets in a roomy box.
const WIDEST_NAME: Dp = dp(420.);

/// The box is `size` large, or as large as its one line when that's `None`. The spinner shows once it's
/// `slow`, which is `None` for an image that isn't on its way. The spinner's place is kept until then,
/// so the name doesn't move.
pub(super) fn unseen(
    id: &ElementId,
    image: &Image,
    size: Option<Size<Pixels>>,
    slow: Option<bool>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let rem = window.rem_size();
    let colors = &cx.theme().colors;
    let muted = colors.text_muted;
    let icon_size = cx.density().icon(IconSize::Medium);
    let icon = Icon::new(IconName::FileImage)
        .size(IconSize::Medium)
        .color(muted);
    let spinner = (slow == Some(true)).then(|| Spinner::new(child_id(id, "spinner")).grows_in());
    let name = SharedString::from(image_name(&image.alt).to_string());
    let filled = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(GAP)
        .size_full()
        .rounded(cx.density().radius_md)
        .overflow_hidden()
        .bg(colors.surface_panel)
        .text_color(muted);
    let fits = |(width, height): (Dp, Dp)| {
        size.is_none_or(|size| {
            size.width >= width.to_pixels(rem) && size.height >= height.to_pixels(rem)
        })
    };
    let filled = match size {
        Some(size) if fits(ROOMY) => {
            let taken = (PADDING * 2. + GAP).to_pixels(rem);
            let left = Size {
                width: size.width - taken - icon_size.to_pixels(rem),
                height: size.height - taken - SPINNER.to_pixels(rem),
            };
            let line = cx.density().body.line_height;
            let icon = div().flex().flex_none().items_center().h(line).child(icon);
            let named = div()
                .flex()
                .gap(GAP)
                .child(icon)
                .child(wrapped(name, left, window, cx));
            let spinner = spinner.map(|spinner| spinner.exact_size(SPINNER));
            filled
                .flex_col()
                .child(div().size(SPINNER).children(spinner))
                .child(named)
        }
        _ if fits(ONE_LINE) => {
            let spinner = spinner.map(|spinner| spinner.size(IconSize::Medium));
            let spinner = div().flex_none().size(icon_size).children(spinner);
            filled
                .justify_start()
                .px(PADDING)
                .child(icon)
                .child(FadeText::new(name, |colors| colors.surface_panel))
                .children(slow.map(|_| spinner))
        }
        _ if fits(ICON_ONLY) => match spinner {
            Some(spinner) => filled.child(spinner.size(IconSize::Medium)),
            None => filled.child(icon),
        },
        _ => filled,
    };
    filled.into_any_element()
}

/// `name` on as many whole lines as fit in `room`, fading out at the last when it has more.
fn wrapped(
    name: SharedString,
    room: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let rem = window.rem_size();
    let line = cx.density().body.line_height;
    let width = room.width.min(WIDEST_NAME.to_pixels(rem));
    let lines = (room.height / line.to_pixels(rem)).floor().max(1.);
    let needs = height_at(width, div().child(name.clone()), window, cx) / line.to_pixels(rem);
    let background = cx.theme().colors.surface_panel;
    let fade = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint_fade(bounds, Edge::Bottom, background, window),
    );
    div()
        .relative()
        .max_w(width)
        .max_h(line * lines)
        .overflow_hidden()
        .child(name)
        .children((needs.round() > lines).then(|| fade.absolute().inset_0()))
}
