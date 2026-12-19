use gpui::{point, px, size};

use super::*;

#[test]
fn a_tiled_edge_never_resizes() {
    let window = size(px(800.), px(600.));
    let corner = point(px(2.), px(2.));
    assert_eq!(
        resize_edge(corner, window, Tiling::default()),
        Some(ResizeEdge::TopLeft)
    );
    assert_eq!(resize_edge(corner, window, Tiling::tiled()), None);
    let left_tiled = Tiling {
        left: true,
        ..Tiling::default()
    };
    assert_eq!(
        resize_edge(corner, window, left_tiled),
        Some(ResizeEdge::Top)
    );
}
