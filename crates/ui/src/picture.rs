//! Decodes picture files into images GPUI can draw, and frees the memory GPUI keeps for them.

use std::{io::Cursor, sync::Arc};

use components::Picture;
use gpui::{App, RenderImage};
use image::{
    DynamicImage, Frame, ImageBuffer, ImageDecoder as _, ImageFormat, ImageReader, Rgba,
    imageops::{self, crop_imm},
    metadata::Orientation,
};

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

/// What people call the format of the picture file in `bytes`, one that [`picture`] could decode.
pub(crate) fn format_name(bytes: &[u8]) -> String {
    let format = match image::guess_format(bytes) {
        Ok(ImageFormat::Jpeg) => "jpeg",
        Ok(format) => format.extensions_str().first().copied().unwrap_or_default(),
        Err(_) => "",
    };
    format.to_uppercase()
}

/// How many pixels a small copy has at most, for a space of half that on a display with twice the pixels.
const THUMBNAIL: (u32, u32) = (156, 104);

/// A small copy of `picture`, cut to the shape of the space it's for. GPUI shrinks a large one so far
/// only roughly.
pub(crate) fn thumbnail(picture: &Picture) -> Arc<RenderImage> {
    let size = picture.image.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let pixels = picture.image.as_bytes(0).unwrap_or_default();
    let Some(pixels) = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, pixels) else {
        return picture.image.clone();
    };
    let scale = (width as f32 / THUMBNAIL.0 as f32).min(height as f32 / THUMBNAIL.1 as f32);
    let cut = |side: u32, to: u32| ((to as f32 * scale).round() as u32).clamp(1, side);
    let (cut_width, cut_height) = (cut(width, THUMBNAIL.0), cut(height, THUMBNAIL.1));
    let (left, top) = ((width - cut_width) / 2, (height - cut_height) / 2);
    let cut = crop_imm(&pixels, left, top, cut_width, cut_height);
    let small = imageops::thumbnail(
        &*cut,
        cut_width.min(THUMBNAIL.0),
        cut_height.min(THUMBNAIL.1),
    );
    Arc::new(RenderImage::new(vec![Frame::new(small)]))
}

/// GPUI keeps a picture until it's told to let go of it.
pub(crate) fn let_go(image: Arc<RenderImage>, cx: &mut App) {
    // Later, since the window being updated isn't there to let go of it until then.
    cx.defer(move |cx| cx.drop_image(image, None));
}

#[cfg(test)]
mod tests;
