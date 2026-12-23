//! A bordered box around something that may be wider than there's room for, which scrolls
//! sideways and shows a bar to drag while the pointer is on it.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    Animation, AnyElement, App, Bounds, DispatchPhase, ElementId, Hitbox, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, ScrollHandle,
    Window, canvas, div, ease_in_out, fill, point, prelude::*, size,
};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, dp};

use crate::{
    Animate, SmoothScroll, child_id, draw_again,
    fade_text::{Edge, paint_fade},
    smooth_scroll::{Scrollable, Sideways},
    transition::{mix, transition},
};

/// How long the bar and the brighter edge take to come and go.
pub(crate) const REVEAL: Duration = Duration::from_millis(120);
/// How thick the bar is, how far it's in from the box, and how close the pointer has to be.
const BAR: Dp = dp(4.);
const INSET: Dp = dp(3.);
const GRAB: Dp = dp(10.);
const SHORTEST: Dp = dp(24.);

#[derive(IntoElement)]
pub(crate) struct ScrollBox {
    id: ElementId,
    content: AnyElement,
    background: ColorRole,
    title: Option<AnyElement>,
    corner: Option<AnyElement>,
    fits: bool,
    hovered: bool,
    scrolled: Dp,
}

struct Kept {
    scroll: SmoothScroll<Sideways>,
    hovered: bool,
    /// How far into the bar it was grabbed, while it's dragged.
    grabbed: Rc<Cell<Option<Pixels>>>,
    /// Whether the content was wider than the box when it was last drawn.
    wide: Rc<Cell<bool>>,
}

impl ScrollBox {
    pub fn new(id: impl Into<ElementId>, content: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            content: content.into_any_element(),
            background: |colors| colors.surface_panel,
            title: None,
            corner: None,
            fits: false,
            hovered: false,
            scrolled: dp(0.),
        }
    }

    pub fn background(mut self, background: ColorRole) -> Self {
        self.background = background;
        self
    }

    /// Goes over the content, and stays put when that scrolls.
    pub fn title(mut self, title: impl IntoElement) -> Self {
        self.title = Some(title.into_any_element());
        self
    }

    /// Goes over the content's top right corner while the pointer is on the box.
    pub fn corner(mut self, corner: impl IntoElement) -> Self {
        self.corner = Some(corner.into_any_element());
        self
    }

    /// Makes it no wider than its content, rather than as wide as there's room for.
    pub fn fits(mut self) -> Self {
        self.fits = true;
        self
    }

    /// Draws it as if the pointer were on it.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// How far along it starts.
    #[cfg(feature = "mocks")]
    pub fn scrolled(mut self, scrolled: Dp) -> Self {
        self.scrolled = scrolled;
        self
    }
}

impl RenderOnce for ScrollBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let start = self.scrolled.to_pixels(window.rem_size());
        let kept = window.use_keyed_state(child_id(&self.id, "kept"), cx, |_, _| {
            let handle = ScrollHandle::new();
            handle.set_offset(point(-start, Pixels::ZERO));
            Kept {
                scroll: SmoothScroll::of(Sideways(handle)),
                hovered: false,
                grabbed: Rc::default(),
                wide: Rc::default(),
            }
        });
        let (scroll, grabbed, wide, hovered) = {
            let kept = kept.read(cx);
            let hovered = self.hovered || kept.hovered || kept.grabbed.get().is_some();
            let (scroll, wide) = (kept.scroll.clone(), kept.wide.clone());
            (scroll, kept.grabbed.clone(), wide, hovered)
        };
        let lit = hovered && wide.get();
        let lights = transition(&child_id(&self.id, "lit"), lit, window, cx);
        let colors = &cx.theme().colors;
        let background = (self.background)(colors);
        let radius = cx.density().radius_md;
        let (rest, bright) = (colors.border, colors.control_outline);

        let bar = (lit || lights.moved()).then(|| {
            let bar = div()
                .absolute()
                .left(INSET)
                .right(INSET)
                .bottom_0()
                .h(GRAB)
                .child(bar(scroll.clone(), grabbed, lit));
            let (from, to) = (f32::from(lights.from), f32::from(lights.to));
            match lights.moved() {
                true => bar
                    .animate(
                        lights.animation_id(&self.id, "bar"),
                        Animation::new(REVEAL).with_easing(ease_in_out),
                        move |bar, delta| bar.opacity(from + (to - from) * delta),
                    )
                    .into_any_element(),
                false => bar.into_any_element(),
            }
        });
        let fades = canvas(|_, _, _| {}, {
            let scroll = scroll.clone();
            move |bounds, _, window, _| {
                let (at, most) = (scroll.target().position(), scroll.target().most());
                if wide.replace(most > HAIRLINE) != (most > HAIRLINE) {
                    draw_again(window);
                }
                // Less than a pixel is a rounding error, and `-0.` is less than `0.` here.
                if at < -HAIRLINE {
                    paint_fade(bounds, Edge::Start, background, window);
                }
                if at > HAIRLINE - most {
                    paint_fade(bounds, Edge::End, background, window);
                }
            }
        })
        .absolute()
        .inset_0();
        let wheel = {
            let (scroll, view) = (scroll.clone(), window.current_view());
            move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                // A wheel that goes up or down is the page's.
                if scroll.takes(event, window) {
                    scroll.wheel(event, view, window, cx);
                    cx.stop_propagation();
                }
            }
        };
        let corner = self
            .corner
            .filter(|_| hovered)
            .map(|corner| div().absolute().top(dp(4.)).right(dp(4.)).child(corner));
        let outside = div()
            .id(self.id.clone())
            .relative()
            .max_w_full()
            .when_else(self.fits, |fits| fits.self_start(), |fills| fills.w_full())
            .overflow_hidden()
            .rounded(radius)
            .border_1()
            .bg(background)
            .on_hover(move |hovered, _, cx| {
                kept.update(cx, |kept, cx| {
                    kept.hovered = *hovered;
                    cx.notify();
                })
            })
            .children(self.title)
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("content")
                            .flex()
                            .overflow_hidden()
                            .track_scroll(&scroll.target().0)
                            .on_scroll(wheel)
                            .child(div().flex_none().min_w_full().child(self.content)),
                    )
                    .child(fades)
                    .children(bar)
                    .children(corner),
            );
        let color = move |lit| if lit { bright } else { rest };
        let (from, to) = (color(lights.from), color(lights.to));
        match lights.moved() {
            true => outside
                .animate(
                    lights.animation_id(&self.id, "edge"),
                    Animation::new(REVEAL).with_easing(ease_in_out),
                    move |outside, delta| outside.border_color(mix(from, to, delta)),
                )
                .into_any_element(),
            false => outside.border_color(to).into_any_element(),
        }
    }
}

/// Where the bar is along `track`, as long to it as what shows is to all there is.
fn thumb(track: Bounds<Pixels>, at: Pixels, most: Pixels, shortest: Pixels) -> (Pixels, Pixels) {
    let width = track.size.width;
    let length = (width * (width / (width + most))).max(shortest).min(width);
    (track.left() + (width - length) * (-at / most), length)
}

/// The bar, which moves the content as it's dragged once it's `ready`.
fn bar(
    scroll: SmoothScroll<Sideways>,
    grabbed: Rc<Cell<Option<Pixels>>>,
    ready: bool,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |track, hitbox: Hitbox, window, cx| {
            let most = scroll.target().most();
            if most <= Pixels::ZERO {
                return;
            }
            let rem = window.rem_size();
            let shortest = SHORTEST.to_pixels(rem);
            let (left, length) = thumb(track, scroll.target().position(), most, shortest);
            let near = hitbox.is_hovered(window) || grabbed.get().is_some();
            let colors = &cx.theme().colors;
            let color = match near {
                true => colors.text_faint,
                false => colors.control_outline,
            };
            let thick = BAR.to_pixels(rem);
            let top = track.bottom() - thick - INSET.to_pixels(rem);
            let bar = Bounds::new(point(left, top), size(length, thick));
            window.paint_quad(fill(bar, color).corner_radii(thick / 2.));
            if !ready {
                return;
            }
            let view = window.current_view();
            let drag = {
                let scroll = scroll.clone();
                move |x: Pixels, grabbed: Pixels, cx: &mut App| {
                    let along = (x - grabbed - track.left()) / (track.size.width - length);
                    scroll.jump_to(-most * along);
                    cx.notify(view);
                }
            };
            window.on_mouse_event({
                let (grabbed, drag, hitbox) = (grabbed.clone(), drag.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    cx.stop_propagation();
                    let x = event.position.x;
                    let on_bar = left <= x && x < left + length;
                    // Anywhere else brings the bar's middle there.
                    let grab = if on_bar { x - left } else { length / 2. };
                    grabbed.set(Some(grab));
                    drag(x, grab, cx);
                }
            });
            window.on_mouse_event({
                let grabbed = grabbed.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    match grabbed.get() {
                        Some(grab) => drag(event.position.x, grab, cx),
                        None if hitbox.is_hovered(window) != near => cx.notify(view),
                        None => {}
                    }
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && grabbed.take().is_some() {
                    cx.stop_propagation();
                    cx.notify(view);
                }
            });
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests;

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use theme::Typeset as _;

    #[derive(IntoElement)]
    struct Sample(&'static str);

    impl RenderOnce for Sample {
        fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
            div()
                .px_3()
                .py(dp(7.))
                .font_family(cx.theme().fonts.code.clone())
                .typeset(cx.density().code)
                .whitespace_nowrap()
                .child(self.0)
        }
    }

    vec![
        mock::Mock::component("scroll_box", "gallery", || {
            const WIDE: &str =
                "let holds = timetable.sailings().filter(|sailing| sailing.waits_for(&train));";
            let sample = |id: &'static str, text| ScrollBox::new(id, Sample(text));
            let boxed = |content: ScrollBox| div().w(dp(360.)).flex().child(content);
            crate::Gallery::new("ScrollBox")
                .section(
                    "At rest",
                    [
                        ("Fits", boxed(sample("fits", "let hold = 3;"))),
                        (
                            "No wider than it has to be",
                            boxed(sample("snug", "3").fits()),
                        ),
                        ("Wider", boxed(sample("wide", WIDE))),
                        ("Partway", boxed(sample("partway", WIDE).scrolled(dp(120.)))),
                        ("At its end", boxed(sample("end", WIDE).scrolled(dp(2000.)))),
                    ]
                    .map(|(label, item)| (label, item.into_any_element())),
                )
                .section(
                    "With the pointer on it",
                    [
                        (
                            "Wider",
                            boxed(
                                sample("wide-hovered", WIDE)
                                    .scrolled(dp(120.))
                                    .hovered(true),
                            ),
                        ),
                        (
                            "A corner and a title",
                            boxed(
                                sample("corner", "let hold = 3;")
                                    .title(div().px_3().child("A title"))
                                    .corner(crate::IconButton::new("copy", crate::IconName::Copy))
                                    .hovered(true),
                            ),
                        ),
                    ]
                    .map(|(label, item)| (label, item.into_any_element())),
                )
                .into_any_element()
        })
        .size(820., 540.),
    ]
}
