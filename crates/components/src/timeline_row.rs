//! One row of a timeline: the line down its left edge, what sits on the line, then the row's
//! content.

use gpui::{
    AnyElement, App, BorderStyle, Bounds, Canvas, Div, Hsla, StyleRefinement, Window, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, quad, relative, size,
};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, Dp, HAIRLINE, dp};

/// The width of the line's column. The content starts after it.
const LINE_COLUMN: Dp = dp(24.);
const LINE_LEFT: Dp = dp(11.);
const LINE: Dp = dp(2.);
const DASH: Dp = dp(3.);
const OPEN_RING: Dp = dp(18.);
const OPEN_DOT: Dp = dp(12.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum TimelineLine {
    #[default]
    None,
    Solid,
    /// Work that isn't committed yet.
    Dashed,
    /// The end of what's shown, fading out.
    Fade,
}

pub enum TimelineNode {
    None,
    /// A commit, dimmer once it's pushed.
    Commit {
        pushed: bool,
    },
    /// A commit from before the branch started, hollow.
    Older,
    /// The commit that's open, ringed.
    Open,
    /// A marker such as HEAD or origin.
    Tick,
    /// Anything else, centered on the line, such as a status ring. Size it with [`on_line`].
    Mark(AnyElement),
}

/// `size`, at most a device pixel off, for something that sits on the line. GPUI rounds
/// each box to whole device pixels, so a node an odd number of them wider than the line would sit
/// half a pixel off it. This is as many wider on each side.
pub fn on_line(size: Dp, window: &Window) -> Dp {
    let rem = window.rem_size();
    let line = window.pixel_snap(LINE.to_pixels(rem));
    let side = window.pixel_snap((size.to_pixels(rem) - line) / 2.);
    Dp::from_pixels(line + side * 2., rem)
}

/// Lays its content out in a row after the line, and takes styles like a `div`.
#[derive(IntoElement)]
pub struct TimelineRow {
    base: Div,
    above: TimelineLine,
    below: TimelineLine,
    node: TimelineNode,
    node_y: Option<Dp>,
    children: Vec<AnyElement>,
}

impl Default for TimelineRow {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineRow {
    pub fn new() -> Self {
        Self {
            base: div(),
            above: TimelineLine::None,
            below: TimelineLine::None,
            node: TimelineNode::None,
            node_y: None,
            children: Vec::new(),
        }
    }

    /// The same line above and below the node.
    pub fn line(self, line: TimelineLine) -> Self {
        self.above(line).below(line)
    }

    pub fn above(mut self, line: TimelineLine) -> Self {
        self.above = line;
        self
    }

    pub fn below(mut self, line: TimelineLine) -> Self {
        self.below = line;
        self
    }

    pub fn node(mut self, node: TimelineNode) -> Self {
        self.node = node;
        self
    }

    /// Where the node sits, from the top. Centered unless set, which suits a row that can grow.
    pub fn node_y(mut self, y: Dp) -> Self {
        self.node_y = Some(y);
        self
    }
}

impl Styled for TimelineRow {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for TimelineRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TimelineRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let line_color = colors.border;
        let segment = |line: TimelineLine| {
            let base = div().absolute().left(LINE_LEFT).w(LINE);
            match line {
                TimelineLine::None => None,
                TimelineLine::Solid => Some(base.bg(line_color)),
                TimelineLine::Fade => Some(base.bg(linear_gradient(
                    180.,
                    linear_color_stop(line_color, 0.),
                    linear_color_stop(theme::faded(line_color, 0.), 1.),
                ))),
                TimelineLine::Dashed => Some(base.child(dashes(line_color))),
            }
        };
        // With nothing on it, a dashed line is painted in one piece, so its dashes run on evenly
        // through rows stacked one under another, such as a list of files.
        let whole = matches!(self.node, TimelineNode::None)
            && self.above == TimelineLine::Dashed
            && self.below == TimelineLine::Dashed;
        let (above, below) = if whole {
            (
                segment(self.above).map(|line| line.top_0().bottom_0()),
                None,
            )
        } else {
            (
                segment(self.above).map(|line| match self.node_y {
                    Some(y) => line.top_0().h(y),
                    None => line.top_0().h(relative(0.5)),
                }),
                segment(self.below).map(|line| match self.node_y {
                    Some(y) => line.top(y).bottom_0(),
                    None => line.top(relative(0.5)).bottom_0(),
                }),
            )
        };
        let dot_size = on_line(dp(10.), window);
        let node = match self.node {
            TimelineNode::None => None,
            TimelineNode::Commit { pushed } => Some(
                div()
                    .size(dot_size)
                    .rounded_full()
                    .bg(match pushed {
                        true => colors.text_faint,
                        false => colors.text_strong,
                    })
                    .into_any_element(),
            ),
            TimelineNode::Older => Some(
                div()
                    .size(dot_size)
                    .rounded_full()
                    .border(dp(1.5))
                    .border_color(colors.text_faint)
                    .bg(colors.surface_panel)
                    .into_any_element(),
            ),
            TimelineNode::Open => Some(
                open_node(colors.text_muted, colors.text_strong, colors.surface_panel)
                    .size(on_line(OPEN_RING, window))
                    .into_any_element(),
            ),
            TimelineNode::Tick => Some(
                div()
                    .w(on_line(dp(16.), window))
                    .h(LINE)
                    .bg(colors.text_muted)
                    .into_any_element(),
            ),
            // The line goes on behind it, and would show through a ring that isn't full.
            TimelineNode::Mark(mark) => Some(
                div()
                    .rounded_full()
                    .bg(colors.surface_panel)
                    .child(mark)
                    .into_any_element(),
            ),
        };

        let column = div()
            .relative()
            .flex_none()
            .self_stretch()
            .w(LINE_COLUMN)
            .children(above)
            .children(below)
            .children(node.map(|node| {
                // Where the line is, as wide and with no height, so any node centers on it.
                div()
                    .absolute()
                    .left(LINE_LEFT)
                    .w(LINE)
                    .h_0()
                    .map(|row| match self.node_y {
                        Some(y) => row.top(y),
                        None => row.top(relative(0.5)),
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().flex_none().child(node))
            }));
        self.base
            .flex()
            .flex_none()
            .child(column)
            .children(self.children)
    }
}

/// The open commit's ring and its dot, painted as one shape. GPUI rounds each box to device
/// pixels on its own, which put a dot laid out in the ring half a pixel off center at some
/// zooms and scales. Insetting it by whole device pixels keeps it centered at any of them.
fn open_node(ring: Hsla, dot: Hsla, background: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let ring_width = bounds.size.width * scale;
            let dot_width = OPEN_DOT.to_pixels(window.rem_size()) * scale;
            let inset = ((ring_width - dot_width) / 2.).round() / scale;
            window.paint_quad(quad(
                bounds,
                bounds.size.width / 2.,
                background,
                HAIRLINE,
                ring,
                BorderStyle::Solid,
            ));
            let dot_bounds = bounds.inset(inset);
            window.paint_quad(fill(dot_bounds, dot).corner_radii(dot_bounds.size.width / 2.));
        },
    )
}

/// Short dashes down the whole height. GPUI has no dashed borders, so they're painted.
fn dashes(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let dash = DASH.to_pixels(window.rem_size());
            let mut y = bounds.top();
            while y < bounds.bottom() {
                let height = dash.min(bounds.bottom() - y);
                window.paint_quad(fill(
                    Bounds::new(point(bounds.left(), y), size(bounds.size.width, height)),
                    color,
                ));
                y += dash * 2.;
            }
        },
    )
    .size_full()
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(all(test, feature = "mocks"))]
mod tests;
