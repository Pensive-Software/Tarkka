//! A ring in a status color that fills to show how much of something is staged.

use gpui::{App, ElementId, Window, div, prelude::*};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, ColorRole, Dp, dp};

use crate::{Callback, OnClick as _, callback};

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum RingFill {
    Empty,
    /// Some of it, such as a few of the uncommitted files.
    Half,
    Full,
}

#[derive(IntoElement)]
pub struct StatusRing {
    id: ElementId,
    fill: RingFill,
    color: ColorRole,
    size: Dp,
    on_click: Option<Callback<()>>,
}

impl StatusRing {
    /// A 10 px ring with a 2 px stroke in `text_muted`.
    pub fn new(id: impl Into<ElementId>, fill: RingFill) -> Self {
        Self {
            id: id.into(),
            fill,
            color: |colors| colors.text_muted,
            size: dp(10.),
            on_click: None,
        }
    }

    /// Picks the color role, such as `|colors| colors.diff_added`.
    pub fn color(mut self, color: ColorRole) -> Self {
        self.color = color;
        self
    }

    pub fn size(mut self, size: Dp) -> Self {
        self.size = size;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for StatusRing {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = (self.color)(&cx.theme().colors);
        let stroke = dp(2.);
        let inner = self.size - stroke * 2.;
        let selector = format!("ring:{}", self.id);
        div()
            .id(self.id)
            .debug_selector(|| selector)
            .flex()
            .flex_none()
            .size(self.size)
            .rounded_full()
            .border(stroke)
            .border_color(color)
            .when(self.fill == RingFill::Full, |ring| ring.bg(color))
            .when(self.fill == RingFill::Half, |ring| {
                // As tall as the ring's inside, since a height of its own rounds separately and
                // can fall a pixel short of the stroke.
                ring.child(div().w(inner / 2.).h_full().rounded_l(inner / 2.).bg(color))
            })
            .when(self.on_click.is_some(), |ring| ring.cursor_pointer())
            .on_click_callback(self.on_click)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    #[derive(Clone, Copy, VariantArray, IntoStaticStr)]
    enum Status {
        Added,
        Modified,
        Removed,
    }

    impl Status {
        fn color(self) -> ColorRole {
            match self {
                Status::Added => |colors| colors.diff_added,
                Status::Modified => |colors| colors.diff_modified,
                Status::Removed => |colors| colors.diff_removed,
            }
        }
    }

    vec![
        mock::Mock::component("status_ring", "gallery", || {
            let ring = |status: Status, fill: RingFill, size: f32| {
                StatusRing::new("ring", fill)
                    .color(status.color())
                    .size(dp(size))
                    .into_any_element()
            };
            crate::Gallery::new("StatusRing")
                .matrix(
                    "File, 10 px",
                    RingFill::VARIANTS,
                    Status::VARIANTS,
                    |fill, status| ring(status, fill, 10.),
                )
                .matrix(
                    "Node, 14 px",
                    RingFill::VARIANTS,
                    Status::VARIANTS,
                    |fill, status| ring(status, fill, 14.),
                )
                .into_any_element()
        })
        .size(640., 420.),
    ]
}

#[cfg(all(test, feature = "mocks"))]
mod tests {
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
}
