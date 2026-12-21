//! Acts on what a frame's layout measured, once the frame is drawn, such as where a row landed.

use gpui::{App, Window};

/// Runs `then` once this frame is drawn and before the next, with what its layout measured.
pub fn after_layout(window: &Window, then: impl FnOnce(&mut Window, &mut App) + 'static) {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the one next-frame call for what a layout measured"
    )]
    window.on_next_frame(then);
}

/// Draws the view being drawn again, for something this frame's layout measured that changes
/// what it draws. Only call it when that changed, or the view draws every frame.
pub fn draw_again(window: &Window) {
    let view = window.current_view();
    after_layout(window, move |_, cx| cx.notify(view));
}
