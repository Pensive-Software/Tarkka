//! Draws an SVG with resvg.
//!
//! A file can't reach anything outside itself. resvg runs no scripts and loads nothing from the web, and
//! `draw` keeps it from opening other files.

use std::sync::Arc;

use model::DrawnSvg;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{ImageHrefResolver, Options, Tree, fontdb::Database},
};

/// How much an SVG is enlarged, to be sharp on a display with twice the pixels.
const SHARP: f32 = 2.;
/// How many pixels the picture has at most. A larger one is drawn smaller.
const MOST_PIXELS: f32 = 1_000_000.;

pub(crate) fn draw(file: &[u8], longest: u32, fonts: Arc<Database>) -> Option<DrawnSvg> {
    let options = Options {
        fontdb: fonts,
        image_href_resolver: ImageHrefResolver {
            // By default this opens the file with that path.
            resolve_string: Box::new(|_, _| None),
            ..Default::default()
        },
        ..Default::default()
    };
    let tree = Tree::from_data(file, &options).ok()?;
    let size = tree.size();
    let scale = SHARP
        .min(longest as f32 / size.width().max(size.height()))
        .min((MOST_PIXELS / (size.width() * size.height())).sqrt());
    let pixels = |side: f32| (side.ceil() * scale).round().max(1.) as u32;
    let resolution = (pixels(size.width()), pixels(size.height()));
    let mut pixels = Pixmap::new(resolution.0, resolution.1)?;
    let scale = Transform::from_scale(scale, scale);
    resvg::render(&tree, scale, &mut pixels.as_mut());
    Some(DrawnSvg {
        pixels: pixels.take_demultiplied(),
        resolution,
        width: size.width().ceil() as u32,
        height: size.height().ceil() as u32,
    })
}

pub(crate) fn fonts() -> Arc<Database> {
    let mut fonts = Database::new();
    fonts.load_system_fonts();
    // resvg leaves text out when none of its fonts are installed.
    fonts.load_font_data(theme::INTER.to_vec());
    fonts.set_sans_serif_family("Inter");
    fonts.set_serif_family("Inter");
    Arc::new(fonts)
}

#[cfg(test)]
mod tests;
