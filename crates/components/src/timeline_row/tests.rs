use super::*;
use crate::{
    RingFill, StatusRing,
    subpixel::{self, Shape},
};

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

type Grid = fn() -> AnyElement;

/// A solid line with `node` on it.
fn on_a_line(node: TimelineNode) -> AnyElement {
    TimelineRow::new()
        .h(dp(30.))
        .line(TimelineLine::Solid)
        .node(node)
        .into_any_element()
}

/// A ring sized to sit on the line, as a view does it.
#[derive(IntoElement)]
struct RingOnALine(RingFill);

impl RenderOnce for RingOnALine {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let ring = StatusRing::new("ring", self.0).size(on_line(dp(14.), window));
        on_a_line(TimelineNode::Mark(ring.into_any_element()))
    }
}

/// How far a node's middle is from the middle of its line, in device pixels. `shape` is both of
/// them, and its top row of pixels is the line alone.
fn off_line(image: &image::RgbaImage, shape: &Shape) -> f32 {
    let on_line = |x: &u32| subpixel::weight(image, *x, shape.top) > 0;
    let mut line = (shape.left..=shape.right).filter(on_line);
    let left = line.next().expect("the line shows above its node");
    let right = line.next_back().unwrap_or(left);
    ((shape.left + shape.right) as f32 - (left + right) as f32) / 2.
}

#[test]
#[cfg_attr(
    any(target_os = "macos", target_os = "windows"),
    ignore = "macOS renders only on the main thread, and Windows CI can't render (PEN-24)"
)]
fn every_node_is_centered_on_its_line() {
    let grids: [(&str, Grid); 5] = [
        ("commit", || {
            subpixel::nudged(|| on_a_line(TimelineNode::Commit { pushed: false }))
        }),
        ("older commit", || {
            subpixel::nudged(|| on_a_line(TimelineNode::Older))
        }),
        ("open commit", || {
            subpixel::nudged(|| on_a_line(TimelineNode::Open))
        }),
        ("tick", || {
            subpixel::nudged(|| on_a_line(TimelineNode::Tick))
        }),
        ("ring", || {
            subpixel::nudged(|| RingOnALine(RingFill::Full).into_any_element())
        }),
    ];
    for (node, grid) in grids {
        subpixel::render_zooms(grid, |zoom, image| {
            let shapes = subpixel::shapes(image);
            // The open commit's dot is a shape of its own inside its ring.
            let inside = |shape: &&Shape| shapes.iter().any(|ring| ring.surrounds(shape));
            let shapes: Vec<_> = shapes.iter().filter(|shape| !inside(shape)).collect();
            assert_eq!(
                shapes.len(),
                64,
                "at {zoom}% zoom, every {node} is on its line"
            );
            for shape in shapes {
                let off = off_line(image, shape);
                assert_eq!(off, 0., "at {zoom}% zoom, a {node} is off its line");
            }
        });
    }
}

#[test]
#[cfg_attr(
    any(target_os = "macos", target_os = "windows"),
    ignore = "macOS renders only on the main thread, and Windows CI can't render (PEN-24)"
)]
fn the_line_doesnt_show_inside_an_empty_ring() {
    subpixel::render_zooms(
        || subpixel::nudged(|| RingOnALine(RingFill::Empty).into_any_element()),
        |zoom, image| {
            let rings = subpixel::shapes(image);
            assert_eq!(
                rings.len(),
                64,
                "at {zoom}% zoom, every ring is on its line"
            );
            for ring in rings {
                let (x, y) = ((ring.left + ring.right) / 2, (ring.top + ring.bottom) / 2);
                let shown = subpixel::weight(image, x, y);
                assert_eq!(shown, 0, "at {zoom}% zoom, a line shows inside its ring");
            }
        },
    );
}
