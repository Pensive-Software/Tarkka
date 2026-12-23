//! One line of text that fades out at its end when it doesn't fit, instead of ending in an
//! ellipsis.

use std::ops::Range;

use gpui::{
    App, Bounds, HighlightStyle, Hsla, Pixels, SharedString, StyledText, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, dp};

/// How far before the end the fade starts.
pub(crate) const FADE: Dp = dp(28.);

#[derive(IntoElement)]
pub struct FadeText {
    text: SharedString,
    background: ColorRole,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
}

impl FadeText {
    /// Fades into `surface_panel` unless told otherwise.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            background: |colors| colors.surface_panel,
            highlights: Vec::new(),
        }
    }

    /// Styles byte ranges of the text, in order, in ways that don't change its width.
    pub fn highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        self.highlights = highlights.into_iter().collect();
        self
    }

    /// The color behind the text, which the fade ends in.
    pub fn background(mut self, background: ColorRole) -> Self {
        self.background = background;
        self
    }
}

impl RenderOnce for FadeText {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let background = (self.background)(&cx.theme().colors);
        let text = self.text.clone();
        let len = text.len();
        div()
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
                        line.width > bounds.size.width
                    },
                    move |bounds, overflows, window, _| {
                        if overflows {
                            paint_fade(bounds, Edge::End, background, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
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

/// Which edge of a box what's in it runs past.
#[derive(Clone, Copy)]
pub(crate) enum Edge {
    Start,
    End,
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
    let (from, size, angle) = match edge {
        Edge::Start => (origin, gpui::size(width, size.height), 270.),
        Edge::End => (
            point(bounds.right() - width, bounds.top()),
            gpui::size(width, size.height),
            90.,
        ),
        // Lines are taller than letters are wide, so they take longer to go.
        Edge::Bottom => {
            let height = (fade * 2.).min(size.height);
            (
                point(bounds.left(), bounds.bottom() - height),
                gpui::size(size.width, height),
                180.,
            )
        }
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
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::gallery::Panel;

    vec![
        mock::Mock::component("fade_text", "gallery", || {
            let line = |text: &'static str| {
                Panel::new(dp(200.), [div().px_2().child(FadeText::new(text))]).into_any_element()
            };
            crate::Gallery::new("FadeText")
                .section(
                    "Fits or not",
                    [
                        ("Fits, no fade", line("feat: add the shell")),
                        (
                            "Too long, fades out",
                            line("feat: open the command palette with Ctrl K"),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 200.),
    ]
}
