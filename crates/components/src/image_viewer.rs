//! One of several images as large as there's room for, with what's known about it over it and all of them
//! small under it.

use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, FontWeight, ObjectFit, Pixels, RenderImage,
    ScrollHandle, SharedString, Size, Window, canvas, div, img, prelude::*, size,
};
use theme::{ActiveTheme, Dp, IconSize, Shadow, Typeset, dp};

use crate::{
    Button, ButtonStyle, Callback, FadeText, Found, Icon, IconButton, IconName, OnClick as _,
    Picture, Spinner, callback, child_id, markdown_text::loaded,
};

/// How much of the window stays around it, on each side.
const AROUND: (f32, f32) = (0.0625, 0.06);
const HEADER: Dp = dp(48.);
const SMALL: (Dp, Dp) = (dp(78.), dp(52.));
const STRIP_PADDING: Dp = dp(10.);
const STRIP: Dp = dp(SMALL.1.0 + STRIP_PADDING.0 * 2. + 1.);
/// A lower one has no small images, which would take too much from the large one.
const LOW: Dp = dp(400.);
/// A narrower one leaves out what's known besides the name.
const NARROW: Dp = dp(800.);
const ARROW: Dp = dp(36.);
/// Around the image, and beside each arrow.
const SPACE: Dp = dp(14.);
const SPINNER: Dp = dp(22.);

/// An image as small as it is under the large one. `None` until it loads, and for one that can't be shown.
pub type Thumbnail = Option<Arc<RenderImage>>;

#[derive(IntoElement)]
pub struct ImageViewer {
    id: ElementId,
    window: Size<Pixels>,
    name: SharedString,
    about: SharedString,
    found: Found,
    images: Vec<Thumbnail>,
    at: usize,
    scroll: ScrollHandle,
    keys: ViewerKeys,
    on_go: Option<Callback<usize>>,
    on_open: Option<Callback<()>>,
    on_close: Option<Callback<()>>,
    on_drawn: Option<Callback<usize>>,
}

#[derive(Clone, Default)]
pub struct ViewerKeys {
    pub previous: Option<SharedString>,
    pub next: Option<SharedString>,
    pub close: Option<SharedString>,
}

impl ImageViewer {
    /// Shows the image `at` its place in `images`, in a window as large as `window`.
    pub fn new(
        id: impl Into<ElementId>,
        images: impl IntoIterator<Item = Thumbnail>,
        at: usize,
        found: Found,
        window: Size<Pixels>,
    ) -> Self {
        Self {
            id: id.into(),
            window,
            name: SharedString::default(),
            about: SharedString::default(),
            found,
            images: images.into_iter().collect(),
            at,
            scroll: ScrollHandle::new(),
            keys: ViewerKeys::default(),
            on_go: None,
            on_open: None,
            on_close: None,
            on_drawn: None,
        }
    }

    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// Where it's from, and what its file is like.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = about.into();
        self
    }

    /// How far the small images are scrolled.
    pub fn scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = scroll.clone();
        self
    }

    pub fn keys(mut self, keys: ViewerKeys) -> Self {
        self.keys = keys;
        self
    }

    /// Called with the place of the image to show.
    pub fn on_go(mut self, handler: Callback<usize>) -> Self {
        self.on_go = Some(handler);
        self
    }

    /// Opens the image in the browser.
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// Called with the place of each image that shows, large or small, each time it's drawn.
    pub fn on_drawn(mut self, handler: Callback<usize>) -> Self {
        self.on_drawn = Some(handler);
        self
    }

    fn header(&self, is_narrow: bool, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let quiet = || {
            div()
                .flex_none()
                .typeset(density.small)
                .text_color(colors.text_faint)
        };
        let count = (self.images.len() > 1).then(|| {
            quiet()
                .debug_selector(|| "image-count".into())
                .child(format!("{} of {}", self.at + 1, self.images.len()))
        });
        let open = self.on_open.clone().map(|open| {
            IconButton::new(child_id(&self.id, "open"), IconName::Globe)
                .on_raised()
                .tooltip("Open in the browser")
                .on_click(move |window, cx| open((), window, cx))
        });
        let close = self.on_close.clone().map(|close| {
            let button = Button::new(child_id(&self.id, "close"), "Close")
                .small()
                .on_click(move |window, cx| close((), window, cx));
            match &self.keys.close {
                Some(keys) => button.shortcut(keys.clone()),
                None => button,
            }
        });
        let name = FadeText::new(self.name.clone(), |colors| colors.surface_panel)
            .whole_in_tooltip(child_id(&self.id, "name"));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(dp(10.))
            .h(HEADER)
            .pl_4()
            .pr(dp(12.))
            .border_b_1()
            .border_color(colors.border_subtle)
            .child(
                Icon::new(IconName::FileImage)
                    .size(IconSize::Medium)
                    .color(colors.text_muted),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(dp(10.))
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text_strong)
                            .child(name),
                    )
                    .children((!is_narrow).then(|| {
                        quiet()
                            .debug_selector(|| format!("image-about:{}", self.about))
                            .child(self.about.clone())
                    })),
            )
            .children(count)
            .children(open)
            .children(close)
    }

    /// The image in a space as large as `room`, or what there is in its place.
    fn shown(&self, room: Size<Pixels>, window: &Window, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        match &self.found {
            Found::Loaded {
                picture,
                spun_until,
            } => {
                let size = fitted(picture, room, window.rem_size());
                let radius = cx.density().radius_md;
                // Its name has the place in it, so one that took another's place fades in too.
                let fade = child_id(&self.id, format!("fade-{}", self.at));
                let line = div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_1()
                    .border_color(colors.border);
                div()
                    .debug_selector(|| "large-image".into())
                    .relative()
                    .flex_none()
                    .w(size.width)
                    .h(size.height)
                    .child(loaded(fade, picture, radius, *spun_until))
                    .child(line)
                    .into_any_element()
            }
            Found::Waiting { slow, .. } => div()
                .size(SPINNER)
                .children(slow.then(|| {
                    Spinner::new(child_id(&self.id, "spinner"))
                        .grows_in()
                        .exact_size(SPINNER)
                }))
                .into_any_element(),
            Found::Failed => {
                let open = self.on_open.clone().map(|open| {
                    Button::new(child_id(&self.id, "open-instead"), "Open it in the browser")
                        .style(ButtonStyle::Secondary)
                        .on_click(move |window, cx| open((), window, cx))
                });
                div()
                    .debug_selector(|| "no-image".into())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .text_center()
                    .text_color(colors.text_muted)
                    .child("Tarkka can't show this image")
                    .children(open)
                    .into_any_element()
            }
        }
    }

    fn arrow(&self, forward: bool) -> Option<IconButton> {
        let count = self.images.len();
        let go = self.on_go.clone().filter(|_| count > 1)?;
        let (id, icon, tooltip, keys, to) = match forward {
            true => (
                "next-image",
                IconName::ChevronRight,
                "Next image",
                &self.keys.next,
                (self.at + 1) % count,
            ),
            false => (
                "previous-image",
                IconName::ChevronLeft,
                "Previous image",
                &self.keys.previous,
                (self.at + count - 1) % count,
            ),
        };
        let button = IconButton::new(child_id(&self.id, id), icon)
            .size(ARROW)
            .tooltip(tooltip)
            .keys(keys.clone())
            .on_click(move |window, cx| go(to, window, cx));
        Some(button)
    }

    fn strip(&self, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        let radius = cx.density().radius_sm;
        let last = self.images.len() - 1;
        let images = self.images.iter().enumerate().map(|(at, image)| {
            let is_shown = at == self.at;
            let content = match image {
                Some(image) => img(image.clone())
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover)
                    .when(!is_shown, |image| image.opacity(0.6))
                    .into_any_element(),
                None => Icon::new(IconName::FileImage)
                    .size(IconSize::Medium)
                    .color(colors.text_faint)
                    .into_any_element(),
            };
            let line = div().absolute().inset_0().rounded(radius);
            let line = match is_shown {
                true => line.border_2().border_color(colors.text_strong),
                false => line.border_1().border_color(colors.border),
            };
            let go = self.on_go.clone();
            div()
                .id(child_id(&self.id, format!("small-{at}")))
                .debug_selector(|| format!("small-image:{at}"))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(SMALL.0)
                .h(SMALL.1)
                .rounded(radius)
                .bg(colors.surface_raised)
                // In the middle while they all fit.
                .when(at == 0, |image| image.ml_auto())
                .when(at == last, |image| image.mr_auto())
                .on_click_callback(go.map(|go| callback(move |window, cx| go(at, window, cx))))
                .child(content)
                .child(line)
                .children(self.noted(at))
        });
        div()
            .id(child_id(&self.id, "strip"))
            .flex()
            .flex_none()
            .gap_2()
            .h(STRIP)
            .p(STRIP_PADDING)
            .border_t_1()
            .border_color(colors.border_subtle)
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .children(images)
            .into_any_element()
    }

    /// Tells that the image `at` that place is drawn, if it isn't scrolled out of what it's in.
    fn noted(&self, at: usize) -> Option<impl IntoElement + use<>> {
        let on_drawn = self.on_drawn.clone()?;
        let note = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            if window.content_mask().bounds.intersects(&bounds) {
                on_drawn(at, window, cx);
            }
        };
        Some(canvas(note, |_, (), _, _| {}).absolute().inset_0())
    }
}

/// As large as it is, unless there's too little `room`.
fn fitted(picture: &Picture, room: Size<Pixels>, rem: Pixels) -> Size<Pixels> {
    let own = size(dp(picture.width as f32), dp(picture.height as f32));
    let own = own.map(|side| side.to_pixels(rem));
    let scale = (room.width / own.width).min(room.height / own.height);
    own.map(|side| (side * scale.min(1.)).max(Pixels::from(1.)))
}

impl RenderOnce for ImageViewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let rem = window.rem_size();
        let size = Size {
            width: self.window.width * (1. - AROUND.0 * 2.),
            height: self.window.height * (1. - AROUND.1 * 2.),
        };
        let has_strip = self.images.len() > 1 && size.height >= LOW.to_pixels(rem);
        let arrows = match self.images.len() {
            1 => Dp::default(),
            _ => (ARROW + SPACE) * 2.,
        };
        let strip = if has_strip { STRIP } else { Dp::default() };
        let line = dp(2.);
        let room = Size {
            width: size.width - (arrows + SPACE * 2. + line).to_pixels(rem),
            height: size.height - (HEADER + strip + SPACE * 2. + line).to_pixels(rem),
        };
        let image = div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .justify_center()
            .child(self.shown(room, window, cx))
            .children(self.noted(self.at));
        div()
            .id(self.id.clone())
            .debug_selector(|| "image-viewer".into())
            .occlude()
            .flex()
            .flex_col()
            .w(size.width)
            .h(size.height)
            .rounded(density.radius_lg)
            .overflow_hidden()
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_panel)
            .shadow(Shadow::Large.layers(cx))
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .text_color(colors.text)
            .child(self.header(size.width < NARROW.to_pixels(rem), cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .gap(SPACE)
                    .p(SPACE)
                    .bg(colors.surface_app)
                    .when(!has_strip, |middle| middle.rounded_b(density.radius_lg))
                    .children(self.arrow(false))
                    .child(image)
                    .children(self.arrow(true)),
            )
            .children(has_strip.then(|| self.strip(cx)))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
