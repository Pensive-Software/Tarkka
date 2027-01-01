//! An image in markdown, as large as there's room for.

mod unseen;

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Bounds, ElementId, Pixels, Point, Size, Window, canvas, div, img,
    prelude::*, size,
};
use markdown::Image;
use theme::{ActiveTheme, Dp, dp};
use web_time::Instant;

use self::unseen::unseen;
use super::MarkdownText;
use crate::{Animate as _, OnClick as _, Picture, callback, child_id};

/// How tall an image gets, so it leaves room for the words around it.
const TALLEST: Dp = dp(480.);
/// The same where only the start of the text shows.
const TALLEST_SMALL: Dp = dp(160.);
/// How tall the box is of one whose size isn't known.
const NAMED: Dp = dp(36.);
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
pub(crate) fn image_name(alt: &str) -> &str {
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
) -> AnyElement {
    let images = text.images.as_ref().filter(|_| image.source.is_some());
    let found = images.map_or(Found::Failed, |images| images.find(image, cx));
    let fitted = fitted(image, &found, text, room, window);
    let content = match &found {
        Found::Loaded {
            picture,
            spun_until,
        } => loaded(child_id(&id, "fade"), picture, *spun_until, cx),
        Found::Waiting { slow, .. } => unseen(&id, image, fitted, Some(*slow), window, cx),
        Found::Failed => unseen(&id, image, None, None, window, cx),
    };
    let note_drawn = images.cloned().map(|images| {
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
    let address = image.address.clone();
    // Over the image, which would be scaled to fit inside it.
    let line = div()
        .absolute()
        .inset_0()
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(colors.border)
        .when(address.is_some(), |line| {
            line.group_hover(GROUP, |line| line.border_color(bright))
        });
    div()
        .id(id)
        .debug_selector(|| "image".into())
        .group(GROUP)
        .relative()
        .flex_none()
        .self_start()
        .max_w_full()
        .map(|frame| match fitted {
            Some(size) => frame.w(size.width).h(size.height),
            None => frame.h(NAMED),
        })
        .on_click_callback(
            address.map(|address| callback(move |_, cx: &mut App| cx.open_url(&address))),
        )
        .child(content)
        .child(line)
        .children(note_drawn)
        .into_any_element()
}

/// Whether `bounds` are less than a screen away from what shows.
fn is_close(bounds: Bounds<Pixels>, window: &Window) -> bool {
    let screen = window.viewport_size().height;
    bounds.top() < screen * 2. && bounds.bottom() > -screen
}

fn loaded(fade: ElementId, picture: &Picture, spun_until: Option<Instant>, cx: &App) -> AnyElement {
    let picture = img(picture.image.clone())
        .size_full()
        .rounded(cx.density().radius_md);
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
