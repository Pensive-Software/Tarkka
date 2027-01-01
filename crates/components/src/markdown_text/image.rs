//! An image in markdown, as large as there's room for.

mod unseen;

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Bounds, Div, ElementId, FontWeight, Pixels, Point, Size, Stateful,
    Window, canvas, div, img, prelude::*, size,
};
use markdown::Image;
use theme::{ActiveTheme, Dp, dp};
use web_time::Instant;

use self::unseen::unseen;
use super::MarkdownText;
use crate::{
    Animate as _, Callback, OnClick as _, Picture, callback, child_id, natural_width,
    prose::follow_link,
};

/// How tall an image gets, so it leaves room for the words around it.
const TALLEST: Dp = dp(480.);
/// The same where only the start of the text shows.
const TALLEST_SMALL: Dp = dp(160.);
/// How tall the box is of one whose size isn't known.
const NAMED: Dp = dp(36.);
/// How tall an image may be to share a row with words, as a badge does.
pub(super) const SMALL: Dp = dp(32.);
const BADGE_RADIUS: Dp = dp(3.);
const GROUP: &str = "markdown-image";
const FADE_IN: Duration = Duration::from_millis(150);

/// What's known of an image.
#[derive(Clone)]
pub enum Found {
    Waiting {
        /// Whether it's been long enough to show a spinner.
        slow: bool,
        /// How many pixels wide and tall it is, for one that was here before.
        size: Option<(u32, u32)>,
    },
    Loaded {
        picture: Picture,
        /// When it took the place of a spinner, to fade in from.
        spun_until: Option<Instant>,
    },
    Failed,
}

/// Where markdown's images come from.
pub trait Images {
    fn find(&self, image: &Image, cx: &App) -> Found;
    /// Called each time `image` is drawn with its corner at `at`, on the screen or close to it. That makes
    /// it the time to load it.
    fn drawn(&self, image: &Image, at: Point<Pixels>, cx: &mut App);
    /// Called for a click on `image`, unless that follows a link.
    fn clicked(&self, image: &Image, window: &mut Window, cx: &mut App);
}

/// Whether `image` is as low as a badge, where its file is `size` pixels wide and tall. One whose height
/// isn't known isn't.
pub fn is_badge(image: &Image, size: Option<(u32, u32)>) -> bool {
    let height = match (image.width, image.height, size) {
        (Some(given), _, Some((width, height))) => given as f32 * height as f32 / width as f32,
        (_, Some(given), _) => given as f32,
        (_, None, Some((_, height))) => height as f32,
        (_, None, None) => return false,
    };
    height <= SMALL.0
}

/// How wide `image` is in a table with `room` for it, in the row of titles if it has a `weight`. Until it
/// loads, that's as wide as it may get.
pub(super) fn wanted_width(
    image: &Image,
    text: &MarkdownText,
    weight: Option<FontWeight>,
    room: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let found = find(image, text, cx);
    match (fitted(image, &found, text, room, window), found) {
        (Some(size), _) => size.width,
        (None, Found::Failed) => named_width(image, text, weight, room, window, cx),
        (None, _) => most_width(image, room, window),
    }
}

/// How wide `image` may get in a table with `room` for it, which is the same before and after it loads.
pub(super) fn most_width(image: &Image, room: Pixels, window: &Window) -> Pixels {
    let given = image.width.map(|width| dp(width as f32));
    given.map_or(room, |given| given.to_pixels(window.rem_size()).min(room))
}

/// How large an image is drawn.
#[derive(Clone, Copy, Default)]
pub(super) struct Drawn {
    pub width: Pixels,
    pub height: Pixels,
    /// Whether it's too tall to share a line with words or other images.
    pub large: bool,
}

pub(super) fn drawn_size(
    image: &Image,
    text: &MarkdownText,
    weight: Option<FontWeight>,
    room: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Drawn {
    let rem = window.rem_size();
    match fitted(image, &find(image, text, cx), text, room, window) {
        Some(size) => Drawn {
            width: size.width,
            height: size.height,
            large: !is_small(size, rem),
        },
        None => Drawn {
            width: named_width(image, text, weight, room, window, cx).min(room),
            height: NAMED.to_pixels(rem),
            large: false,
        },
    }
}

/// Whether `image` is known to be too tall to share a line.
pub(super) fn is_large(
    image: &Image,
    text: &MarkdownText,
    room: Pixels,
    window: &Window,
    cx: &App,
) -> bool {
    let size = fitted(image, &find(image, text, cx), text, room, window);
    size.is_some_and(|size| !is_small(size, window.rem_size()))
}

fn is_small(size: Size<Pixels>, rem: Pixels) -> bool {
    size.height <= SMALL.to_pixels(rem)
}

/// How wide the box with an image's name is.
fn named_width(
    image: &Image,
    text: &MarkdownText,
    weight: Option<FontWeight>,
    room: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let named = div().child(draw("measured".into(), image, text, room, window, cx));
    let named = named.when_some(weight, |named, weight| named.font_weight(weight));
    natural_width(named, window, cx)
}

fn find(image: &Image, text: &MarkdownText, cx: &App) -> Found {
    let images = text.images.as_ref().filter(|_| image.source.is_some());
    images.map_or(Found::Failed, |images| images.find(image, cx))
}

/// Its own size or the one it's given, unless that's too large. `None` while there's no telling, and
/// for one that can't be shown.
fn fitted(
    image: &Image,
    found: &Found,
    text: &MarkdownText,
    room: Pixels,
    window: &Window,
) -> Option<Size<Pixels>> {
    let own = match found {
        Found::Waiting { size, .. } => *size,
        Found::Loaded { picture, .. } => Some((picture.width, picture.height)),
        Found::Failed => return None,
    };
    let own = own.map(|(width, height)| (width as f32, height as f32));
    let given = |length: Option<u32>| length.map(|length| length as f32);
    let (width, height) = match (given(image.width), given(image.height), own) {
        (Some(width), _, Some(own)) => (width, width * own.1 / own.0),
        (None, Some(height), Some(own)) => (height * own.0 / own.1, height),
        (None, None, Some(own)) => own,
        (Some(width), Some(height), None) => (width, height),
        _ => return None,
    };
    let rem = window.rem_size();
    let full = size(dp(width), dp(height)).map(|side| side.to_pixels(rem));
    let tallest = match text.small_images {
        true => TALLEST_SMALL,
        false => TALLEST,
    };
    let scale = (room / full.width)
        .min(tallest.to_pixels(rem) / full.height)
        .min(1.);
    Some(full.map(|side| side * scale))
}

/// What to call an image that says it shows `alt`.
pub fn image_name(alt: &str) -> &str {
    match alt.trim() {
        "" => "Image",
        alt => alt,
    }
}

/// `image` of `text` in a space `room` wide. Without images to find it in, it's only named.
pub(super) fn draw(
    id: ElementId,
    image: &Image,
    text: &MarkdownText,
    room: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let found = find(image, text, cx);
    let fitted = fitted(image, &found, text, room, window);
    let is_badge = matches!(found, Found::Loaded { .. })
        && fitted.is_some_and(|size| is_small(size, window.rem_size()));
    let content = match &found {
        Found::Loaded {
            picture,
            spun_until,
        } => {
            let radius = match is_badge {
                true => BADGE_RADIUS,
                false => cx.density().radius_md,
            };
            loaded(child_id(&id, "fade"), picture, radius, *spun_until)
        }
        Found::Waiting { slow, .. } => unseen(&id, image, fitted, Some(*slow), window, cx),
        Found::Failed => unseen(&id, image, None, None, window, cx),
    };
    let note_drawn = text.images.clone().map(|images| {
        let image = image.clone();
        let note = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            if is_close(bounds, window) {
                images.drawn(&image, bounds.origin, cx);
            }
        };
        canvas(note, |_, (), _, _| {}).absolute().inset_0()
    });
    let colors = &cx.theme().colors;
    let bright = colors.control_outline;
    // Over the image, which would be scaled to fit inside it.
    let line = div()
        .absolute()
        .inset_0()
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(colors.border)
        .when(image.address.is_some(), |line| {
            line.group_hover(GROUP, |line| line.border_color(bright))
        });
    div()
        .id(id)
        .debug_selector(|| "image".into())
        .group(GROUP)
        .relative()
        .flex_none()
        .max_w_full()
        .map(|frame| match fitted {
            Some(size) => frame.w(size.width).h(size.height),
            None => frame.h(NAMED),
        })
        .on_click_callback(on_click(image, text, &found))
        .child(content)
        .children((!is_badge).then_some(line))
        .children(note_drawn)
}

/// Follows its link if it's in one. A badge or one that can't be shown opens in the browser, and any other
/// is for `images` to show.
fn on_click(image: &Image, text: &MarkdownText, found: &Found) -> Option<Callback<()>> {
    let size = match found {
        Found::Waiting { size, .. } => *size,
        Found::Loaded { picture, .. } => Some((picture.width, picture.height)),
        Found::Failed => None,
    };
    let is_linked = image.address != image.source;
    let opens = is_linked || matches!(found, Found::Failed) || is_badge(image, size);
    if let Some(images) = text.images.as_ref().filter(|_| !opens) {
        let (image, images) = (image.clone(), images.clone());
        return Some(callback(move |window, cx| {
            images.clicked(&image, window, cx)
        }));
    }
    let address = image.address.clone()?;
    let on_link = text.on_link.clone();
    Some(callback(move |window, cx| {
        follow_link(address.clone(), on_link.as_ref(), window, cx)
    }))
}

/// Whether `bounds` are less than a screen away from what shows.
fn is_close(bounds: Bounds<Pixels>, window: &Window) -> bool {
    let screen = window.viewport_size().height;
    bounds.top() < screen * 2. && bounds.bottom() > -screen
}

/// It fades in from when its spinner went, if it had one.
pub(crate) fn loaded(
    fade: ElementId,
    picture: &Picture,
    radius: Dp,
    spun_until: Option<Instant>,
) -> AnyElement {
    let picture = img(picture.image.clone()).size_full().rounded(radius);
    let Some(spun_until) = spun_until else {
        return picture.into_any_element();
    };
    picture
        .animate(fade, Animation::new(FADE_IN), |picture, delta| {
            picture.opacity(delta)
        })
        .starting_at(spun_until)
        .into_any_element()
}

#[cfg(feature = "mocks")]
pub(crate) mod mocks;
#[cfg(feature = "mocks")]
pub(super) use mocks::mocks;
