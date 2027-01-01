//! One line of text that fades out at its end when it doesn't fit, instead of ending in an
//! ellipsis, and the fades that boxes draw where they cut off what's in them.

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    App, Bounds, Canvas, ElementId, Empty, HighlightStyle, Hsla, Pixels, ScrollHandle,
    SharedString, StyledText, Window, canvas, div, fill, linear_color_stop, linear_gradient, point,
    prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, dp};

use crate::{DrawnApart as _, tooltip::text_tooltip};

/// How far before the end the fade starts.
pub(crate) const FADE: Dp = dp(28.);

#[derive(IntoElement)]
pub struct FadeText {
    text: SharedString,
    background: ColorRole,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    tooltip: Option<ElementId>,
}

impl FadeText {
    /// `background` is the color behind the text, which the fade ends in, so a row that fills under
    /// the pointer passes its hover's color meanwhile.
    pub fn new(text: impl Into<SharedString>, background: ColorRole) -> Self {
        Self {
            text: text.into(),
            background,
            highlights: Vec::new(),
            tooltip: None,
        }
    }

    /// Shows the whole text in a tooltip when it doesn't fit.
    pub fn whole_in_tooltip(mut self, id: impl Into<ElementId>) -> Self {
        self.tooltip = Some(id.into());
        self
    }

    /// Styles byte ranges of the text, in order, in ways that don't change its width.
    pub fn highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        self.highlights = highlights.into_iter().collect();
        self
    }
}

impl RenderOnce for FadeText {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let background = (self.background)(&cx.theme().colors);
        let text = self.text.clone();
        let len = text.len();
        let cut = Rc::new(Cell::new(false));
        let tooltip = self.tooltip.map(|id| {
            let (cut, whole) = (cut.clone(), text_tooltip(self.text.clone()));
            (id, move |window: &mut Window, cx: &mut App| {
                match cut.get() {
                    true => whole(window, cx),
                    false => cx.new(|_| Empty).into(),
                }
            })
        });
        let line = div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(StyledText::new(self.text).with_highlights(self.highlights))
            .child(
                canvas(
                    move |bounds, window, _| {
                        // Measured with the inherited text style, so it matches what's drawn.
                        let style = window.text_style();
                        let font_size = style.font_size.to_pixels(window.rem_size());
                        let line = window.text_system().shape_line(
                            text,
                            font_size,
                            &[style.to_run(len)],
                            None,
                        );
                        cut.set(line.width > bounds.size.width);
                        cut.get()
                    },
                    move |bounds, overflows, window, _| {
                        if overflows {
                            paint_fade(bounds, Edge::End, background, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        match tooltip {
            Some((id, tooltip)) => line.id(id).with_tooltip(tooltip).into_any_element(),
            None => line.into_any_element(),
        }
    }
}

/// Fades a line of elements out into `background` where what it's in cuts it off. It's the last
/// child of the line, which has to be positioned and as wide as everything in it.
pub fn fade_cut(background: ColorRole, cx: &App) -> impl IntoElement + use<> {
    let background = background(&cx.theme().colors);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let shown = window.content_mask().bounds.intersect(&bounds);
            if shown.right() < bounds.right() {
                paint_fade(shown, Edge::End, background, window);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Fades what scrolls through `scroll` into `background` at its top and bottom, wherever there's more
/// past them. It goes over the box that scrolls, as a later child of the same parent, and keeps clear
/// of corners rounded by `radius`.
pub(crate) fn scroll_fades(scroll: &ScrollHandle, background: Hsla, radius: Dp) -> Canvas<()> {
    let scroll = scroll.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (at, most) = (scroll.offset().y, scroll.max_offset().y);
            // Less than a pixel is a rounding error.
            if at < -HAIRLINE {
                paint_fade(bounds, Edge::Top, background, window);
            }
            if at > HAIRLINE - most {
                paint_fade(bounds, Edge::Bottom, background, window);
            }
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .left(radius)
    .right(radius)
}

/// Which edge of a box what's in it runs past.
#[derive(Clone, Copy)]
pub(crate) enum Edge {
    Start,
    End,
    Top,
    Bottom,
}

/// Paints `background` over the last stretch of `bounds` toward `edge`, from clear to solid.
pub(crate) fn paint_fade(
    bounds: Bounds<Pixels>,
    edge: Edge,
    background: Hsla,
    window: &mut Window,
) {
    let fade = FADE.to_pixels(window.rem_size());
    let Bounds { origin, size } = bounds;
    let width = fade.min(size.width);
    // Lines are taller than letters are wide, so they take longer to go. The top and bottom of a
    // short box can both fade, so each keeps to its half.
    let height = (fade * 2.).min(size.height / 2.);
    let (from, size, angle) = match edge {
        Edge::Start => (origin, gpui::size(width, size.height), 270.),
        Edge::End => (
            point(bounds.right() - width, bounds.top()),
            gpui::size(width, size.height),
            90.,
        ),
        Edge::Top => (origin, gpui::size(size.width, height), 0.),
        Edge::Bottom => (
            point(bounds.left(), bounds.bottom() - height),
            gpui::size(size.width, height),
            180.,
        ),
    };
    window.paint_quad(fill(
        Bounds::new(from, size),
        linear_gradient(
            angle,
            linear_color_stop(theme::faded(background, 0.), 0.),
            // Solid a few pixels early, so no sliver of a glyph shows at the edge.
            linear_color_stop(background, 0.85),
        ),
    ));
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests hover and click at window pixels"
)]
mod tests;
