//! Decodes picture files into images GPUI can draw, and frees the memory GPUI keeps for them.

use std::{io::Cursor, sync::Arc};

use components::Picture;
use gpui::{App, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, metadata::Orientation};

/// The most bytes of pixels to decode. A file of a few KB can claim to have any number of them.
const LARGEST: u64 = 160 * 1024 * 1024;

/// Decodes the picture file in `bytes`, and shrinks the picture until neither side is longer than
/// `longest`. Gives `None` when `bytes` isn't a picture that can be decoded, or has more than `LARGEST`.
/// Decoding is slow, so call this off the UI thread.
pub(crate) fn picture(bytes: &[u8], longest: u32) -> Option<Picture> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    if decoder.total_bytes() > LARGEST {
        return None;
    }
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turned);
    let (width, height) = (image.width(), image.height());
    let image = match width.max(height) > longest {
        true => image.thumbnail(longest, longest),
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
pub(crate) fn let_go(image: Arc<RenderImage>, cx: &mut App) {
    // Later, since the window being updated isn't there to let go of it until then.
    cx.defer(move |cx| cx.drop_image(image, None));
}
