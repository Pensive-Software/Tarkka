//! The three panes of a conflicted file with each as tall as its own lines, so where nothing went
//! into the result it closes to a line, joined to each side's lines by a band that narrows to it.

mod cells;
mod frame;
mod layout;
mod measured_row;
#[cfg(feature = "mocks")]
mod mocks;
mod opening;
mod walk;

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, ListState, MouseButton, Pixels, Point, Size, Style, Window, div,
    point, prelude::*, relative, size,
};
use theme::{ActiveTheme, Dp, HAIRLINE, dp};

#[cfg(feature = "mocks")]
pub(crate) use self::mocks::mocks;
pub use self::opening::{CrossingLine, Opening};
use self::{
    cells::Cells,
    frame::frame_conflicts,
    layout::Layout,
    opening::Moving,
    walk::{Walk, walk},
};
use crate::Answer;

/// Which pane from the left the result is, between ours and theirs.
const RESULT: usize = 1;

/// A conflict in the panes.
#[derive(Clone, Debug)]
pub struct ClosedConflict {
    /// The rows it takes, its bar first.
    pub rows: Range<usize>,
    /// How many lines each pane has under the bar: ours, the result, theirs.
    pub lines: [usize; 3],
    /// Whether the result has a bar, for something its lines can't say.
    pub result_bar: bool,
    /// The hue of each pane's frame.
    pub answers: [Option<Answer>; 3],
}

/// What the panes last drew, kept by whoever draws them.
#[derive(Clone, Default)]
pub struct ClosedPanesState(Rc<RefCell<Drawn>>);

#[derive(Default)]
struct Drawn {
    rows: [Range<usize>; 3],
    /// How tall the result was in each conflict in view.
    results: HashMap<usize, Pixels>,
    /// The opening under way, and how tall the result was before it.
    opening: Option<(usize, Pixels)>,
    /// How far through it is.
    progress: f32,
}

impl ClosedPanesState {
    /// The rows each pane last showed, from the left. One that closes over a conflict another
    /// is in the middle of shows rows far past the other's.
    pub fn rows(&self) -> [Range<usize>; 3] {
        self.0.borrow().rows.clone()
    }
}

type Cell = Rc<dyn Fn(usize, usize, &mut Window, &mut App) -> Option<AnyElement>>;

#[derive(IntoElement)]
pub struct ClosedPanes {
    list: ListState,
    state: ClosedPanesState,
    conflicts: Vec<ClosedConflict>,
    current: Option<usize>,
    cell: Cell,
    opening: Option<Opening>,
}

impl ClosedPanes {
    /// The room beside each side's lines for the band that joins them to the result.
    pub const BAND: Dp = dp(28.);

    /// The panes over `list`, which they fill and scroll with. Its rows are
    /// [`Self::measured_row`]s. `cell` makes what a row has in a pane, by where the pane is from
    /// the left. It's asked only for rows in view that the pane has something on.
    pub fn new(
        list: ListState,
        state: ClosedPanesState,
        conflicts: Vec<ClosedConflict>,
        cell: impl Fn(usize, usize, &mut Window, &mut App) -> Option<AnyElement> + 'static,
    ) -> Self {
        Self {
            list,
            state,
            conflicts,
            current: None,
            cell: Rc::new(cell),
            opening: None,
        }
    }

    /// Which conflict to mark as the one a step went to.
    pub fn current(mut self, current: Option<usize>) -> Self {
        self.current = current;
        self
    }

    pub fn opening(mut self, opening: Option<Opening>) -> Self {
        self.opening = opening;
        self
    }
}

impl RenderOnce for ClosedPanes {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let opening = self.opening.as_ref();
        let clock = opening.map(|opening| opening.clock(self.state.clone()));
        div()
            .absolute()
            .inset_0()
            .children(clock)
            .child(Columns(self))
    }
}

struct Columns(ClosedPanes);

impl IntoElement for Columns {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Columns {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some("closed-panes".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.draw(bounds, window, cx)
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        elements: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for element in elements {
                element.paint(window, cx);
            }
        });
    }
}

impl Columns {
    /// Lays out and places what's in view, in the order it's painted.
    fn draw(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let opening = self.0.opening.take();
        let ClosedPanes {
            list,
            state,
            conflicts,
            current,
            cell,
            ..
        } = &self.0;
        let layout = Layout::new(conflicts, bounds.size.width, window, cx);
        let mut cells = Cells::new(&layout, cell, window, cx);
        cells.moving = opening.and_then(|opening| Moving::new(opening, state, &mut cells));
        let top = list.logical_scroll_top();
        let top = (top.item_ix, top.offset_in_item);
        let walks = walk(list.item_count(), top, bounds.size.height, &mut cells);
        let (made, moving) = cells.finish();

        let mut drawing = Drawing {
            origin: bounds.origin,
            elements: Vec::new(),
            window,
            cx,
        };
        shield_sides(&layout, bounds.size.height, &mut drawing);
        made.place(&walks, &layout, moving.as_ref(), &mut drawing);
        divide(&walks, &layout, &mut drawing);
        let results = frame_conflicts(&walks, &layout, *current, &mut drawing);
        if let Some(moving) = moving {
            moving.place(&walks, &layout, &mut drawing);
        }

        let mut drawn = state.0.borrow_mut();
        drawn.rows = walks.each_ref().map(Walk::rows);
        drawn.results = results;
        drawing.elements
    }
}

/// Elements in the order they're painted, placed in a view that starts at `origin`.
struct Drawing<'a> {
    origin: Point<Pixels>,
    elements: Vec<AnyElement>,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl Drawing<'_> {
    fn place(&mut self, element: impl IntoElement, at: Point<Pixels>, room: Size<AvailableSpace>) {
        let mut element = element.into_any_element();
        element.prepaint_as_root(self.origin + at, room, self.window, self.cx);
        self.elements.push(element);
    }

    fn place_laid_out(&mut self, mut element: AnyElement, at: Point<Pixels>) {
        element.prepaint_at(self.origin + at, self.window, self.cx);
        self.elements.push(element);
    }
}

fn exactly(width: Pixels, height: Pixels) -> Size<AvailableSpace> {
    size(width.into(), height.into())
}

/// Keeps a click beside a side's lines from placing the cursor.
fn shield_sides(layout: &Layout, height: Pixels, drawing: &mut Drawing) {
    for left in [Pixels::ZERO, layout.third * 2.] {
        let shield = div()
            .size_full()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let room = exactly(layout.third, height);
        drawing.place(shield, point(left, Pixels::ZERO), room);
    }
}

/// Draws the lines between the panes, as far down as the longest of them goes.
fn divide(walks: &[Walk; 3], layout: &Layout, drawing: &mut Drawing) {
    let ends = walks.each_ref().map(Walk::ends).into_iter();
    let ends = ends.reduce(|[top, bottom], ends| [top.min(ends[0]), bottom.max(ends[1])]);
    let [top, bottom] = ends.unwrap_or_default();
    let color = drawing.cx.theme().colors.border_subtle;
    for left in [layout.third, layout.third * 2.] {
        let line = div().size_full().bg(color);
        drawing.place(line, point(left, top), exactly(HAIRLINE, bottom - top));
    }
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests lay the panes out in window pixels"
)]
mod tests;
