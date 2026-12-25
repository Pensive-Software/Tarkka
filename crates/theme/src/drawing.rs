//! Fails a flow that reads the theme or density between draws, when they're the last window's to
//! draw rather than the reader's own.

use gpui::{App, Global};

/// Whether the theme and density may be read. Only flows set it, so the app never panics here.
struct Readable(bool);

impl Global for Readable {}

/// Panics from now on when the theme or density is read between draws. Before the first draw
/// there's only one of each.
pub fn check_reads(cx: &mut App) {
    cx.set_global(Readable(true));
}

/// Call it as a window starts to draw.
pub fn begin_draw(cx: &mut App) {
    if cx.has_global::<Readable>() {
        cx.set_global(Readable(true));
        // Runs after the draw.
        cx.defer(|cx| cx.set_global(Readable(false)));
    }
}

#[track_caller]
pub(crate) fn check(cx: &App) {
    assert!(
        cx.try_global::<Readable>()
            .is_none_or(|readable| readable.0),
        "between draws, read the theme and density from the window, with theme::WindowTheme"
    );
}
