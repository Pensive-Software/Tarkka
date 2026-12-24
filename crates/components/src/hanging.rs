//! Hangs a popup on the control that opened it: under it, or over it when it doesn't fit under and
//! there's more room over it. It's never taller than the room it has, and stays in the window.

use gpui::{
    AnyElement, App, AvailableSpace, Pixels, Window, canvas, deferred, point, prelude::*, size,
};
use theme::{Dp, dp};

/// How far the popup is from its control, and at least from the window's top and bottom.
const GAP: Dp = dp(4.);

/// `popup`, which is given the most it can be tall, on the control it's a child of. The control
/// must be `relative`.
pub(crate) fn hanging(
    popup: impl FnOnce(Pixels, &mut Window, &mut App) -> AnyElement + 'static,
) -> impl IntoElement {
    let place = canvas(
        move |control, window, cx| {
            let gap = GAP.to_pixels(window.rem_size());
            let frame = window.client_inset().unwrap_or_default();
            let bottom = window.viewport_size().height - frame;
            let right = window.viewport_size().width - frame;
            // A control the window cuts off can start past its bottom.
            let top = control.top().min(bottom);
            let under = bottom - control.bottom() - gap * 2.;
            let over = top - frame - gap * 2.;

            let mut popup = popup(under.max(over), window, cx);
            let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let fitted = popup.layout_as_root(room, window, cx);
            // One that opened over its control stays there when finding in it makes it shorter.
            let was_over = window.use_keyed_state("over", cx, |_, _| false);
            let is_over = match *was_over.read(cx) {
                true => fitted.height <= over,
                false => fitted.height > under && over > under,
            };
            was_over.update(cx, |was_over, _| *was_over = is_over);

            let left = control.left().min(right - fitted.width).max(frame);
            let top = match is_over {
                true => top - gap - fitted.height,
                false => control.bottom() + gap,
            };
            popup.prepaint_at(point(left, top), window, cx);
            popup
        },
        |_, mut popup, window, cx| popup.paint(window, cx),
    );
    deferred(place.absolute().inset_0()).priority(1)
}
