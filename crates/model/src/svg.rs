//! How views have an SVG file drawn, which takes another process.

use gpui::Global;

/// Draws an SVG file with neither side longer than a number of pixels. Gives `None` for one that's
/// broken, or takes too long or too much memory. It blocks, so call it off the UI thread. Not set where
/// there are no processes.
#[derive(Clone, Copy)]
pub struct SvgDrawer(pub fn(&[u8], u32) -> Option<DrawnSvg>);

impl Global for SvgDrawer {}

pub struct DrawnSvg {
    /// RGBA, row by row from the top.
    pub pixels: Vec<u8>,
    /// How many pixels wide and tall it was drawn.
    pub resolution: (u32, u32),
    /// The size it has in its file.
    pub width: u32,
    pub height: u32,
}
