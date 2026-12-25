//! Draws the pictures Git stopped on: takes the bytes of one apart into an image GPUI shows.

use std::{io::Cursor, sync::Arc};

use components::{Picture, Preview};
use gpui::{App, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, metadata::Orientation};
use model::Version;

/// The longest side a picture is kept at, enough for how big it shows on a sharp display.
const LONGEST: u32 = 1024;

/// Slow, so call it off the UI thread. `None` when there's no file.
pub(super) fn preview(version: &Version) -> Option<Preview> {
    let bytes = version.bytes()?;
    Some(Preview {
        picture: picture(bytes),
        bytes: bytes.len(),
    })
}

/// None for bytes that aren't a picture GPUI can show.
fn picture(bytes: &[u8]) -> Option<Picture> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turned);
    let (width, height) = (image.width(), image.height());
    let image = match width.max(height) > LONGEST {
        true => image.thumbnail(LONGEST, LONGEST),
        false => image,
    };
    let mut pixels = image.into_rgba8();
    // GPUI draws BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
        width,
        height,
    })
}

/// GPUI keeps a picture until it's told to let go of it.
pub(super) fn let_go(image: Arc<RenderImage>, cx: &mut App) {
    // Later, since the window being updated isn't there to let go of it until then.
    cx.defer(move |cx| cx.drop_image(image, None));
}
