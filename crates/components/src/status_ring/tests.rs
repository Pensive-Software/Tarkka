use super::*;
use crate::subpixel;

#[test]
#[cfg_attr(
    any(target_os = "macos", target_os = "windows"),
    ignore = "macOS renders only on the main thread, and Windows CI can't render (PEN-24)"
)]
fn a_half_ring_fills_to_its_stroke() {
    subpixel::render_zooms(
        || {
            subpixel::nudged(|| {
                let ring = |size| StatusRing::new("ring", RingFill::Half).size(dp(size));
                div()
                    .flex()
                    .gap(dp(4.))
                    .child(ring(10.))
                    .child(ring(14.))
                    .into_any_element()
            })
        },
        |zoom, image| {
            let shapes = subpixel::shapes(image);
            assert_eq!(shapes.len(), 128, "at {zoom}% zoom, every ring renders");
            for ring in shapes {
                // Just left of center, the fill meets the stroke above and below, so no pixel
                // down that column is less than half covered.
                let x = (ring.left + ring.right) / 2 - 2;
                let solid = subpixel::weight(image, x, (ring.top + ring.bottom) / 2);
                let gaps = (ring.top..=ring.bottom)
                    .filter(|&y| subpixel::weight(image, x, y) * 2 < solid)
                    .count();
                assert_eq!(gaps, 0, "at {zoom}% zoom, a half ring's fill leaves a gap");
            }
        },
    );
}
