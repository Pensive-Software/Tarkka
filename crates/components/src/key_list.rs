//! A raised list of what each key does, which scrolls when it's taller than there's room for.

use gpui::{App, Pixels, ScrollEvent, SharedString, Window, canvas, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, Shadow, Typeset, dp};

use crate::{
    Kbd, SmoothScroll,
    fade_text::{Edge, paint_fade},
};

const WIDTH: Dp = dp(384.);

#[derive(IntoElement)]
pub struct KeyList {
    rows: Vec<(SharedString, Vec<SharedString>)>,
    tallest: Option<Pixels>,
}

impl KeyList {
    /// Each row is what the keys do, then the keys, which each do it or a side of it.
    pub fn new(rows: impl IntoIterator<Item = (SharedString, Vec<SharedString>)>) -> Self {
        Self {
            rows: rows.into_iter().collect(),
            tallest: None,
        }
    }

    pub fn tallest(mut self, tallest: Option<Pixels>) -> Self {
        self.tallest = tallest;
        self
    }
}

impl RenderOnce for KeyList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state("key-list-scroll", cx, |_, _| SmoothScroll::new());
        let scroll = kept.read(cx).clone();
        let colors = &cx.theme().colors;
        let density = cx.density();
        let background = colors.surface_raised;
        let rows = self.rows.into_iter().map(|(label, keys)| {
            div()
                .flex()
                // Keys that don't fit beside what they do go under it.
                .flex_wrap()
                .flex_none()
                .items_center()
                .gap_x_2()
                .min_h(density.row_height)
                .child(div().max_w_full().child(label))
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_1()
                        .children(keys.into_iter().map(|keys| Kbd::new(keys).bright(true))),
                )
        });
        let wheel = {
            let (scroll, view) = (scroll.clone(), window.current_view());
            move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                scroll.wheel(event, view, window, cx);
                cx.stop_propagation();
            }
        };
        let list = div()
            .id("keys")
            .flex()
            .flex_col()
            .min_h_0()
            .px_3p5()
            .py_2()
            .overflow_hidden()
            .track_scroll(scroll.handle())
            .on_scroll(wheel)
            .children(rows);
        let more = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let handle = scroll.handle();
                if -handle.offset().y < handle.max_offset().y - HAIRLINE {
                    paint_fade(bounds, Edge::Bottom, background, window);
                }
            },
        );
        div()
            .debug_selector(|| "key-list".into())
            .relative()
            .flex()
            .flex_col()
            .w(WIDTH)
            .max_w_full()
            .when_some(self.tallest, |list, tallest| list.max_h(tallest))
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.control_outline)
            .bg(background)
            .shadow(Shadow::Medium.layers(cx))
            .typeset(density.body)
            .text_color(colors.text)
            .occlude()
            .child(list)
            // Clear of the rounded corners.
            .child(
                more.absolute()
                    .top_0()
                    .bottom_0()
                    .left(density.radius_lg)
                    .right(density.radius_lg),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
