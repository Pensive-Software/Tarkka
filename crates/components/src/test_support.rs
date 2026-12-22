//! What tests of components share.

use std::time::Duration;

use gpui::{Pixels, VisualTestContext};

/// `gpui::px` for tests, which work in window pixels.
#[expect(clippy::disallowed_methods, reason = "tests work in window pixels")]
pub(crate) const fn px(pixels: f32) -> Pixels {
    gpui::px(pixels)
}

/// Lets `duration` pass a frame at a time, since tests have no display to ask for the next one.
pub(crate) fn run_frames(cx: &mut VisualTestContext, duration: Duration) {
    const FRAMES: u32 = 20;
    for _ in 0..FRAMES {
        cx.executor().advance_clock(duration / FRAMES);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }
}
