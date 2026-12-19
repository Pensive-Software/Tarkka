use super::*;
use crate::subpixel;

#[test]
#[cfg_attr(
    any(target_os = "macos", target_os = "windows"),
    ignore = "macOS renders only on the main thread, and Windows CI can't render (PEN-24)"
)]
fn the_open_commits_dot_is_centered_in_its_ring() {
    subpixel::render_zooms(
        || {
            subpixel::nudged(|| {
                TimelineRow::new()
                    .h(dp(30.))
                    .node(TimelineNode::Open)
                    .into_any_element()
            })
        },
        |zoom, image| {
            let shapes = subpixel::shapes(image);
            let mut rings = 0;
            for ring in &shapes {
                for dot in shapes.iter().filter(|dot| ring.surrounds(dot)) {
                    rings += 1;
                    let off = (dot.center.0 - ring.center.0, dot.center.1 - ring.center.1);
                    assert!(
                        off.0.abs() < 0.1 && off.1.abs() < 0.1,
                        "at {zoom}% zoom, a dot sits {off:?} device pixels off its ring's center"
                    );
                }
            }
            assert_eq!(rings, 64, "at {zoom}% zoom, every ring has its dot");
        },
    );
}
