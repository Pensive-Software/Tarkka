//! Tooltips and drag previews, which GPUI draws apart from the window and without its text style.

use gpui::{
    AnyView, App, Context, Entity, Pixels, Point, StatefulInteractiveElement, Window, div,
    prelude::*,
};
use theme::ActiveTheme;

/// GPUI's own tooltips and drags, in the interface's font. Without it, they ask for the system's
/// font, and GPUI panics in a browser, which has none.
pub trait DrawnApart: StatefulInteractiveElement {
    #[expect(clippy::disallowed_methods, reason = "sets the font here")]
    fn with_tooltip(self, build: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip(move |window, cx| {
            let view = build(window, cx);
            cx.new(|_| Apart(view)).into()
        })
    }

    #[expect(clippy::disallowed_methods, reason = "sets the font here")]
    fn with_drag<T: 'static, W: Render>(
        self,
        value: T,
        build: impl Fn(&T, Point<Pixels>, &mut Window, &mut App) -> Entity<W> + 'static,
    ) -> Self {
        self.on_drag(value, move |value, at, window, cx| {
            let view = build(value, at, window, cx).into();
            cx.new(|_| Apart(view))
        })
    }
}

impl<E: StatefulInteractiveElement> DrawnApart for E {}

struct Apart(AnyView);

impl Render for Apart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .font_family(cx.theme().fonts.ui.clone())
            .child(self.0.clone())
    }
}

#[cfg(test)]
mod tests;
