//! How something that may take a while to load shows up: blank at first, since it's nearly always
//! there at once, then a spinner, then what loaded fading in where the spinner was.

use std::time::Duration;

use components::{Animate as _, Spinner};
use gpui::{Animation, IntoElement, Styled, div, prelude::*};
use theme::{Dp, dp};

/// How long the wait stays blank before it shows a spinner.
pub(crate) const SLOW: Duration = Duration::from_millis(300);
/// Half the landing screen's logo.
const SPINNER: Dp = dp(32.);
const FADE_IN: Duration = Duration::from_millis(150);

/// The spinner of a slow load, growing in at the center of what it's in.
pub(crate) fn spinner(id: &'static str) -> impl IntoElement {
    div()
        .debug_selector(|| id.into())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(Spinner::new(id).exact_size(SPINNER).grows_in())
}

/// `element` fading in from clear the first time it draws.
pub(crate) fn fade_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: &'static str,
) -> impl IntoElement {
    element.animate(id, Animation::new(FADE_IN), |element, delta| {
        element.opacity(delta)
    })
}
