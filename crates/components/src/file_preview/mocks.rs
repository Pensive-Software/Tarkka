use std::sync::Arc;

use gpui::{RenderImage, div, prelude::*};
use image::{Frame, RgbaImage};
use theme::dp;

use super::{FilePreview, Picture, Preview};
use crate::gallery::Panel;

/// A plain picture `width` by `height`.
fn picture(width: u32, height: u32) -> Picture {
    let pixels = RgbaImage::from_pixel(width, height, [0x8f, 0x5a, 0x2c, 0xff].into());
    Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
        width,
        height,
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("file_preview", "gallery", || {
            let preview = |picture, bytes, dimmed| {
                let preview = FilePreview::new(Preview { picture, bytes }).dimmed(dimmed);
                let preview = div().flex().justify_center().child(preview);
                Panel::new(dp(240.), [preview]).into_any_element()
            };
            crate::Gallery::new("FilePreview")
                .section(
                    "A picture",
                    [
                        (
                            "Shrunk to fit",
                            preview(Some(picture(640, 320)), 48_200, false),
                        ),
                        (
                            "At its own size",
                            preview(Some(picture(32, 32)), 612, false),
                        ),
                        ("Dismissed", preview(Some(picture(256, 256)), 4_198, true)),
                    ],
                )
                .section(
                    "Any other file",
                    [("Only its size", preview(None, 2_516_582, false))],
                )
                .into_any_element()
        })
        .size(900., 560.),
    ]
}
