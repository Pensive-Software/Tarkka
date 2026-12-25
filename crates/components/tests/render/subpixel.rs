//! Renders an element at many zooms and sub-pixel offsets, and finds the shapes it paints, for
//! tests that check its parts line up wherever it lands on the device-pixel grid.

use gpui::{AnyElement, App, Window, div, prelude::*, relative};
use image::RgbaImage;
use theme::{ActiveTheme, dp};

/// Copies of the element across and down the grid. Each is nudged a little further than the last.
const COPIES: usize = 8;

/// One shape the render paints: touching pixels that differ from the background.
pub struct Shape {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    /// Its center of mass in device pixels, each pixel counted by its `weight`.
    pub center: (f32, f32),
}

impl Shape {
    /// Whether `other` lies wholly inside this shape's bounds, such as a dot in its ring.
    pub fn surrounds(&self, other: &Shape) -> bool {
        self.left < other.left
            && self.top < other.top
            && other.right < self.right
            && other.bottom < self.bottom
    }
}

/// Renders `grid` at every zoom from 80% to 200% in steps of 5, and calls `check` with each
/// zoom and its render. Returns without calling it where nothing can render
/// headless.
pub fn render_zooms(grid: fn() -> AnyElement, mut check: impl FnMut(u32, &RgbaImage)) {
    let mock = mock::Mock::component("subpixel", "grid", grid);
    for zoom in (80..=200).step_by(5) {
        let cell = mock::matrix::Cell {
            size: mock::matrix::WindowSize {
                width: 640,
                height: 640,
            },
            zoom,
            density: theme::DensityPreset::Calm,
        };
        let Some(image) = mock.render_in(&cell).expect("the grid renders") else {
            return;
        };
        check(zoom, &image);
    }
}

/// A grid of the elements `build` makes on the panel color, each nudged a little further than
/// the last, so they land at many fractions of a device pixel.
pub fn nudged(build: fn() -> AnyElement) -> AnyElement {
    Nudged(build).into_any_element()
}

#[derive(IntoElement)]
struct Nudged(fn() -> AnyElement);

impl RenderOnce for Nudged {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The app's root sets the zoom's rem size, and a mock has no root.
        window.set_rem_size(theme::rem_size(window, cx));
        let nudge = |copy: usize| relative(copy as f32 * 0.0173);
        div()
            .size_full()
            .bg(cx.theme().colors.surface_panel)
            .children((0..COPIES).map(|row| {
                div().flex().children((0..COPIES).map(|column| {
                    div().relative().size(dp(40.)).child(
                        div()
                            .absolute()
                            .top(nudge(row))
                            .left(nudge(column))
                            .child((self.0)()),
                    )
                }))
            }))
    }
}

/// How far a pixel's color is from the background, which is the top-left pixel's. An
/// antialiased edge pixel is as far as it is covered.
pub fn weight(image: &RgbaImage, x: u32, y: u32) -> u32 {
    let background = image.get_pixel(0, 0).0;
    let pixel = image.get_pixel(x, y).0;
    (0..3)
        .map(|i| pixel[i].abs_diff(background[i]) as u32)
        .sum()
}

/// Every shape in `image`. Tests build unoptimized, so this weighs each pixel once, and skips
/// background ones, which most are, before the slower work.
pub fn shapes(image: &RgbaImage) -> Vec<Shape> {
    let (width, height) = image.dimensions();
    let background = image.get_pixel(0, 0).0;
    let at = |x: u32, y: u32| (y * width + x) as usize;
    // Each pixel's weight until a shape takes it, and then 0.
    let mut unclaimed = vec![0; at(0, height)];
    let mut painted = Vec::new();
    for (index, pixel) in (0..).zip(image.as_raw().as_chunks().0) {
        if *pixel != background {
            let (x, y) = (index % width, index / width);
            unclaimed[at(x, y)] = weight(image, x, y);
            painted.push((x, y));
        }
    }
    let mut shapes = Vec::new();
    for (x, y) in painted {
        let weight = std::mem::take(&mut unclaimed[at(x, y)]);
        if weight == 0 {
            continue;
        }
        let mut shape = Shape {
            left: x,
            top: y,
            right: x,
            bottom: y,
            center: (0., 0.),
        };
        let (mut total, mut sum_x, mut sum_y) = (0., 0., 0.);
        let mut stack = vec![(x, y, weight)];
        while let Some((x, y, weight)) = stack.pop() {
            let w = weight as f32;
            total += w;
            sum_x += (x as f32 + 0.5) * w;
            sum_y += (y as f32 + 0.5) * w;
            shape.left = shape.left.min(x);
            shape.top = shape.top.min(y);
            shape.right = shape.right.max(x);
            shape.bottom = shape.bottom.max(y);
            let neighbors = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            for (x, y) in neighbors {
                if x < width && y < height {
                    let weight = std::mem::take(&mut unclaimed[at(x, y)]);
                    if weight > 0 {
                        stack.push((x, y, weight));
                    }
                }
            }
        }
        shape.center = (sum_x / total, sum_y / total);
        shapes.push(shape);
    }
    shapes
}
