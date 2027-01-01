use image::RgbaImage;

use super::*;

#[test]
fn a_thumbnail_is_cut_from_the_middle_of_any_shape() {
    let blue = Rgba([255, 0, 0, 255]);
    let gray = Rgba([90, 90, 90, 255]);
    for (width, height) in [
        (3000, 40),
        (40, 3000),
        (1, 3000),
        (3000, 1),
        (1, 1),
        (900, 600),
    ] {
        // Gray at both ends, where a wide or tall one is cut.
        let is_at_end = |at: u32, side: u32| at.abs_diff(side / 2) * 4 > side;
        let pixels = RgbaImage::from_fn(width, height, |x, y| {
            let ends =
                (width > height && is_at_end(x, width)) || (height > width && is_at_end(y, height));
            if ends && width.abs_diff(height) > 1000 {
                gray
            } else {
                blue
            }
        });
        let small = thumbnail(&Picture {
            image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
            width,
            height,
        });
        let size = small.size(0);
        assert!(
            size.width.0 <= 156 && size.height.0 <= 104,
            "{width}×{height}"
        );
        let pixels = small.as_bytes(0).unwrap().chunks(4);
        assert!(
            pixels.into_iter().all(|it| it == blue.0),
            "{width}×{height}"
        );
    }
}

#[test]
fn a_photo_or_a_web_page_with_an_svg_inside_isnt_one() {
    let svg = "<?xml version='1.0'?><!-- Made by hand --><!DOCTYPE svg><svg/>";
    assert!(is_svg(svg.as_bytes()));
    assert!(!is_svg(b"<!DOCTYPE html><html><svg/></html>"));
    assert!(!is_svg(b"\x89PNG\r\n\x1a\n<svg/>"));
}
