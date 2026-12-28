//! The outline around a thread that isn't a row in a list.

use gpui::{AnyElement, App, Div, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{Spacing, Thread, offers};
use crate::{Callback, OnClick as _, Tone, callback};

#[derive(IntoElement)]
pub struct ThreadCard {
    thread: Thread,
    current: bool,
    rows: Vec<AnyElement>,
    on_click: Option<Callback<()>>,
}

impl ThreadCard {
    pub(crate) const BORDER: Dp = dp(1.);
    pub(super) const SPACING: Spacing = Spacing {
        left: dp(12.),
        right: dp(12.),
        line: dp(5.),
        after_text: dp(12.),
    };

    /// The outline goes inside the thread's width.
    pub fn new(thread: Thread) -> Self {
        Self {
            thread,
            current: false,
            rows: Vec::new(),
            on_click: None,
        }
    }

    /// Whether it's the one being read in the list of comments.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// Go under the thread, across the card, each with a line over it.
    pub fn rows(mut self, rows: impl IntoIterator<Item = AnyElement>) -> Self {
        self.rows.extend(rows);
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for ThreadCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let border = (Self::BORDER * 2.).to_pixels(window.rem_size());
        let inside = self.thread.width - border;
        let rows = (self.rows.into_iter()).map(|row| {
            div()
                .border_t_1()
                .border_color(colors.border_subtle)
                .child(row)
        });
        div()
            .id(self.thread.id.clone())
            .group(offers::CARD)
            .relative()
            .w_full()
            .overflow_hidden()
            .rounded(density.radius_md)
            .border_1()
            .border_color(match self.thread.problem {
                Some(_) => Tone::Error.outline(colors),
                None => colors.control_outline,
            })
            .bg(colors.surface_app)
            .typeset(density.body)
            .text_color(colors.text)
            .when(self.on_click.is_some(), |card| {
                card.hover(|card| card.border_color(colors.text_faint))
            })
            .on_click_callback(self.on_click)
            .child(self.thread.width(inside))
            .children(rows)
            .when(self.current, |card| {
                card.child(edge(cx).rounded_l(density.radius_md))
            })
    }
}

/// The bar down the left of the comment being read.
pub(crate) fn edge(cx: &App) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(dp(4.))
        .bg(cx.theme().colors.accent_solid)
}
