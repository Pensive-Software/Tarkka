//! A bordered box around something that may be wider than there's room for, which scrolls
//! sideways and shows a bar to drag while the pointer is on it.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Context, Div, DragMoveEvent, ElementId, Empty, MouseButton, Pixels,
    ScrollEvent, ScrollHandle, Stateful, Window, canvas, div, point, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, dp};

use crate::{
    SmoothScroll, child_id, draw_again,
    fade_text::{Edge, paint_fade},
    smooth_scroll::{Scrollable, Sideways},
};

/// How thick the bar is, how far it's in from the box, and how close the pointer has to be.
const BAR: Dp = dp(4.);
const INSET: Dp = dp(3.);
const GRAB: Dp = dp(10.);
const SHORTEST: Dp = dp(24.);
const GROUP: &str = "scroll-box";
const BAR_GROUP: &str = "scroll-bar";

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
    /// How far into the bar it was grabbed, while it's dragged.
    grabbed: Rc<Cell<Option<Pixels>>>,
}

/// What a drag of the bar carries. The box it's in knows that it's its own.
struct Dragged;

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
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
    #[cfg(feature = "mocks")]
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
                grabbed: Rc::default(),
            }
        });
        let Kept { scroll, grabbed } = kept.read(cx);
        let (scroll, grabbed) = (scroll.clone(), grabbed.clone());
        if !cx.has_active_drag() {
            grabbed.set(None);
        }
        let shown = self.hovered || grabbed.get().is_some();
        let wide = scroll.target().most() > HAIRLINE;
        let colors = &cx.theme().colors;
        let background = (self.background)(colors);
        let bright = colors.control_outline;

        let bar = wide.then(|| {
            bar(scroll.clone(), grabbed, window, cx).when(!shown, |bar| {
                bar.invisible().group_hover(GROUP, |bar| bar.visible())
            })
        });
        let fades = canvas(|_, _, _| {}, {
            let scroll = scroll.clone();
            move |bounds, _, window, _| {
                let (at, most) = (scroll.target().position(), scroll.target().most());
                if wide != (most > HAIRLINE) {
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
        let corner = self.corner.map(|corner| {
            div()
                .absolute()
                .top(dp(4.))
                .right(dp(4.))
                .when(!shown, |corner| {
                    corner
                        .invisible()
                        .group_hover(GROUP, |corner| corner.visible())
                })
                .child(corner)
        });
        div()
            .id(self.id)
            .group(GROUP)
            .relative()
            .max_w_full()
            .when_else(self.fits, |fits| fits.self_start(), |fills| fills.w_full())
            .overflow_hidden()
            .rounded(cx.density().radius_md)
            .border_1()
            .border_color(if wide && shown { bright } else { colors.border })
            .when(wide, |outside| {
                outside.hover(|outside| outside.border_color(bright))
            })
            .bg(background)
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
            )
    }
}

/// The bar, as long to its track as what shows is to all there is, which moves the content when
/// it's dragged.
fn bar(
    scroll: SmoothScroll<Sideways>,
    grabbed: Rc<Cell<Option<Pixels>>>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let rem = window.rem_size();
    let room = scroll.target().0.bounds().size.width;
    let (at, most) = (scroll.target().position(), scroll.target().most());
    let track = room - (INSET * 2.).to_pixels(rem);
    let shortest = SHORTEST.to_pixels(rem);
    let length = (track * (room / (room + most))).max(shortest).min(track);
    let colors = &cx.theme().colors;
    let bright = colors.text_faint;
    let color = match grabbed.get() {
        Some(_) => bright,
        None => colors.control_outline,
    };
    let view = window.current_view();
    let taken = grabbed.clone();
    div()
        .id("bar")
        .absolute()
        .left(INSET)
        .right(INSET)
        .bottom_0()
        .h(GRAB)
        // A press that misses the bar isn't one on what the box is in.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_drag_move(move |event: &DragMoveEvent<Dragged>, _, cx| {
            if let Some(grabbed) = grabbed.get() {
                let left = event.event.position.x - grabbed - event.bounds.left();
                scroll.jump_to(-most * (left / (event.bounds.size.width - length)));
                cx.notify(view);
            }
        })
        .child(
            div()
                .id("thumb")
                .group(BAR_GROUP)
                .absolute()
                .left((track - length) * (-at / most))
                .w(length)
                .h_full()
                .on_drag(Dragged, move |_, at, _, cx| {
                    taken.set(Some(at.x));
                    cx.new(|_| Dragged)
                })
                .child(
                    div()
                        .absolute()
                        .bottom(INSET)
                        .h(BAR)
                        .w_full()
                        .rounded_full()
                        .bg(color)
                        .group_hover(BAR_GROUP, |bar| bar.bg(bright)),
                ),
        )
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
