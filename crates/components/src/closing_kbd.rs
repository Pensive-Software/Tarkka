//! The key beside the control it works, which closes up, space and all, while the key would do
//! something else, as while typing.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Div, ElementId, Pixels, SharedString, Window, div, ease_out_quint,
    prelude::*,
};
use theme::dp;

use crate::{
    Animate, Kbd, natural_width,
    transition::{Transition, transition},
};

const CLOSE: Duration = Duration::from_millis(180);

#[derive(IntoElement)]
pub struct ClosingKbd {
    id: ElementId,
    kbd: Kbd,
    closed: bool,
}

impl ClosingKbd {
    pub fn new(id: impl Into<ElementId>, keys: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kbd: Kbd::new(keys),
            closed: false,
        }
    }

    pub fn bright(mut self, bright: bool) -> Self {
        self.kbd = self.kbd.bright(bright);
        self
    }

    /// Whether the key would do something else for now.
    pub fn closed(mut self, closed: bool) -> Self {
        self.closed = closed;
        self
    }
}

impl RenderOnce for ClosingKbd {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let gap = gap(window);
        let width = natural_width(self.kbd.clone(), window, cx);
        let change = transition(&self.id, self.closed, window, cx);
        let kbd = div().flex().flex_none().overflow_hidden().child(self.kbd);
        closing(kbd, &self.id, change, move |kbd: Div, open| {
            kbd.ml(gap * open).w(width * open).opacity(open)
        })
    }
}

/// The room a [`ClosingKbd`] for `keys` takes beside its control while it's open.
pub(crate) fn room(keys: SharedString, window: &mut Window, cx: &mut App) -> Pixels {
    gap(window) + natural_width(Kbd::new(keys), window, cx)
}

fn gap(window: &Window) -> Pixels {
    dp(8.).to_pixels(window.rem_size())
}

/// Sets how open `element` is with `set`, from 0 to 1, moving with the keys that `change` closes.
pub(crate) fn closing<E: IntoElement + 'static>(
    element: E,
    id: &ElementId,
    change: Transition<bool>,
    set: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    let open = |closed| if closed { 0. } else { 1. };
    let (from, to) = (open(change.from), open(change.to));
    if !change.moved() {
        return set(element, to).into_any_element();
    }
    let close = Animation::new(CLOSE).with_easing(ease_out_quint());
    element
        .animate(
            change.animation_id(id, "closing"),
            close,
            move |element, delta| set(element, from + (to - from) * delta),
        )
        .into_any_element()
}
