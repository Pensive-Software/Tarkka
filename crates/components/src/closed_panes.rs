//! The three panes of a conflicted file with each as tall as its own lines, so where nothing went
//! into the result it closes to a line, joined to each side's lines by a band that narrows to it.

mod walk;

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    Animation, AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, ElementId,
    GlobalElementId, InspectorElementId, LayoutId, ListState, MouseButton, PathBuilder, Pixels,
    Point, Size, Style, Window, canvas, div, ease_out_quint, point, prelude::*, relative, size,
};
use theme::{ActiveTheme, Dp, HAIRLINE, dp};

use self::walk::{Heights, Walk, walk};
use crate::{
    Animate, Answer, ConflictEdge, Pane, PaneRow,
    answer_buttons::answer_fill,
    conflict_row::{EDGE, in_hue},
};

/// Which pane from the left the result is, between ours and theirs.
const RESULT: usize = 1;

/// A result with more lines than this opens at once, since each one is laid out as it moves.
const MOST_MOVING: usize = 200;

/// A conflict in the panes.
#[derive(Clone, Debug)]
pub struct ClosedConflict {
    /// The rows it takes, its bar first.
    pub rows: Range<usize>,
    /// How many lines each pane has under the bar: ours, the result, theirs.
    pub lines: [usize; 3],
    /// The hue of each pane's frame.
    pub answers: [Option<Answer>; 3],
}

/// Makes a line as the panes draw, in the text style around them.
type MakeLine = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// A line crossing from a side into the result, by the rows it leaves and lands on.
pub struct CrossingLine {
    pub from: usize,
    pub to: usize,
    pub line: MakeLine,
}

/// What a new answer changes in the result, which opens or closes to fit it.
pub struct Opening {
    /// Tells one from the next, which starts from its beginning.
    pub nth: usize,
    pub conflict: usize,
    /// The pane the lines cross from.
    pub from: Pane,
    pub lines: Vec<CrossingLine>,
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
            cell: Rc::new(cell),
            opening: None,
        }
    }

    pub fn opening(mut self, opening: Option<Opening>) -> Self {
        self.opening = opening;
        self
    }

    /// A row of the list under the panes, there to be measured and not drawn.
    pub fn measured_row(cells: [Option<AnyElement>; 3]) -> impl IntoElement {
        let cells = cells.into_iter().enumerate().map(|(pane, cell)| {
            div()
                .flex_1()
                .min_w_0()
                .when(pane == RESULT, |cell| cell.pl(HAIRLINE))
                .when(pane != RESULT, |cell| cell.pl(Self::BAND))
                .children(cell)
        });
        LaidOut(div().flex().w_full().children(cells).into_any_element())
    }
}

/// Takes the room its element would, and leaves it out of the frame: an invisible one would still
/// draw what it defers, such as a card that hangs from it.
struct LaidOut(AnyElement);

impl IntoElement for LaidOut {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LaidOut {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

impl RenderOnce for ClosedPanes {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        // The panes read how far an opening is from here. Animating them would put them under
        // another id while it lasts, which starts every other animation in them over.
        let clock = self.opening.as_ref().map(|opening| {
            let state = self.state.clone();
            let slide = Animation::new(PaneRow::SLIDE).with_easing(ease_out_quint());
            let id = ElementId::NamedInteger("opening".into(), opening.nth as u64);
            div().absolute().animate(id, slide, move |clock, delta| {
                state.0.borrow_mut().progress = delta;
                clock
            })
        });
        div()
            .absolute()
            .inset_0()
            .children(clock)
            .child(Columns(self))
    }
}

/// The result of one conflict on its way to fitting its lines.
struct Moving {
    conflict: usize,
    /// Where each line starts under the conflict's top once it's there.
    tops: Vec<Pixels>,
    /// How tall it ends up, and how tall it is now.
    whole: Pixels,
    shown: Pixels,
    progress: f32,
}

/// Where the cells go in panes of some width, and how tall what isn't laid out counts as.
struct Measures {
    starts: [Pixels; 3],
    widths: [Pixels; 3],
    band: Pixels,
    edge: Pixels,
    bar: Pixels,
    line: Pixels,
}

impl Measures {
    fn new(width: Pixels, window: &Window, cx: &App) -> Self {
        let rem = window.rem_size();
        let band = ClosedPanes::BAND.to_pixels(rem);
        let pane = width / 3.;
        Self {
            starts: [Pixels::ZERO, pane + HAIRLINE, pane * 2. + band],
            widths: [pane - band, pane - HAIRLINE, pane - band],
            band,
            edge: EDGE.to_pixels(rem),
            bar: cx.density().row_height.to_pixels(rem),
            line: cx.density().code.line_height.to_pixels(rem),
        }
    }
}

/// Elements in the order they're painted, placed in a view that starts at `origin`.
struct Placed {
    origin: Point<Pixels>,
    elements: Vec<AnyElement>,
}

impl Placed {
    fn place(
        &mut self,
        element: impl IntoElement,
        at: Point<Pixels>,
        room: Size<AvailableSpace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut element = element.into_any_element();
        element.prepaint_as_root(self.origin + at, room, window, cx);
        self.elements.push(element);
    }
}

/// The panes' cells, each laid out the first time it's asked how tall it is.
struct Cells<'a> {
    columns: &'a Columns,
    measures: &'a Measures,
    moving: Option<Moving>,
    made: Made,
    window: &'a mut Window,
    cx: &'a mut App,
}

/// The cells laid out so far and how tall each is, by its row and pane.
type Made = HashMap<(usize, usize), (Option<AnyElement>, Pixels)>;

impl Cells<'_> {
    /// How tall what `pane` has on `row` is, before a result that's opening cuts it off.
    fn natural(&mut self, row: usize, pane: usize) -> Pixels {
        if !self.columns.shows(row, pane) {
            return Pixels::ZERO;
        }
        if let Some((_, height)) = self.made.get(&(row, pane)) {
            return *height;
        }
        let (window, cx) = (&mut *self.window, &mut *self.cx);
        let Some(cell) = (self.columns.0.cell)(row, pane, window, cx) else {
            return Pixels::ZERO;
        };
        let mut cell = div().w_full().child(cell).into_any_element();
        let room = size(
            self.measures.widths[pane].into(),
            AvailableSpace::MinContent,
        );
        let height = cell.layout_as_root(room, window, cx).height;
        self.made.insert((row, pane), (Some(cell), height));
        height
    }

    /// How far the result that's `opening` is.
    fn moving(&mut self, opening: &Opening) -> Option<Moving> {
        let conflict = self.columns.0.conflicts.get(opening.conflict)?;
        if conflict.lines[RESULT] > MOST_MOVING {
            return None;
        }
        let edge = self.measures.edge;
        let (from, progress) = {
            let mut drawn = self.columns.0.state.0.borrow_mut();
            let last = drawn.results.get(&opening.conflict).copied();
            match drawn.opening {
                Some((nth, from)) if nth == opening.nth => (from, drawn.progress),
                _ => {
                    let from = last.unwrap_or(edge);
                    drawn.opening = Some((opening.nth, from));
                    (from, drawn.progress)
                }
            }
        };
        let mut whole = Pixels::ZERO;
        let first = conflict.rows.start + 1;
        let tops = (first..first + conflict.lines[RESULT]).map(|row| {
            let top = whole;
            whole += self.natural(row, RESULT);
            top
        });
        let tops = tops.collect();
        let whole = whole.max(edge);
        Some(Moving {
            conflict: opening.conflict,
            tops,
            whole,
            shown: from + (whole - from) * progress,
            progress,
        })
    }
}

impl Heights for Cells<'_> {
    fn full(&mut self, row: usize) -> Pixels {
        let natural = [0, 1, 2].map(|pane| self.natural(row, pane));
        natural.into_iter().fold(Pixels::ZERO, Pixels::max)
    }

    /// Outside a conflict the panes stay level.
    fn own(&mut self, row: usize, pane: usize) -> Pixels {
        let Some(at) = self.columns.conflict_at(row) else {
            return self.full(row);
        };
        let natural = self.natural(row, pane);
        if pane != RESULT {
            return natural;
        }
        let conflict = &self.columns.0.conflicts[at];
        let nth = row - conflict.rows.start;
        let mut own = natural;
        if nth == 0 && conflict.lines[RESULT] == 0 {
            own = self.measures.edge;
        }
        if let Some(moving) = self.moving.as_ref().filter(|it| it.conflict == at) {
            if let Some(top) = nth.checked_sub(1).and_then(|line| moving.tops.get(line)) {
                own = (moving.shown - *top).clamp(Pixels::ZERO, natural);
            }
            // What it hasn't closed over yet goes under its lines.
            if row + 1 == conflict.rows.end {
                own += (moving.shown - moving.whole).max(Pixels::ZERO);
            }
        }
        own
    }
}

struct Columns(ClosedPanes);

impl IntoElement for Columns {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Columns {
    /// The conflict `row` is in, by where it is among them.
    fn conflict_at(&self, row: usize) -> Option<usize> {
        let conflicts = &self.0.conflicts;
        let at = conflicts.partition_point(|conflict| conflict.rows.end <= row);
        conflicts.get(at)?.rows.contains(&row).then_some(at)
    }

    /// Whether `pane` has anything on `row`, which in a conflict it has only down to its last
    /// line there.
    fn shows(&self, row: usize, pane: usize) -> bool {
        let Some(at) = self.conflict_at(row) else {
            return true;
        };
        let conflict = &self.0.conflicts[at];
        match row - conflict.rows.start {
            0 => pane != RESULT,
            nth => nth <= conflict.lines[pane],
        }
    }

    /// About how tall `rows` are together in `pane`, without laying them out.
    fn rough(&self, rows: Range<usize>, pane: usize, measures: &Measures) -> Pixels {
        let overlap = |a: &Range<usize>, b: &Range<usize>| {
            a.end.min(b.end).saturating_sub(a.start.max(b.start))
        };
        let conflicts = &self.0.conflicts;
        let first = conflicts.partition_point(|conflict| conflict.rows.end <= rows.start);
        let mut lines = rows.len();
        let mut tops = Pixels::ZERO;
        for conflict in &conflicts[first..] {
            let Range { start, end } = conflict.rows;
            if start >= rows.end {
                break;
            }
            let own = start + 1..start + 1 + conflict.lines[pane];
            lines = lines + overlap(&rows, &own) - overlap(&rows, &(start..end));
            if rows.contains(&start) {
                tops += match pane {
                    RESULT if conflict.lines[RESULT] == 0 => measures.edge,
                    RESULT => Pixels::ZERO,
                    _ => measures.bar,
                };
            }
        }
        tops + measures.line * lines as f32
    }

    /// Draws the frame around the conflict at `at`, whose top and bottom each pane has at `ends`.
    fn frame(
        &self,
        at: usize,
        ends: [[Pixels; 2]; 3],
        measures: &Measures,
        placed: &mut Placed,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Measures {
            starts,
            widths,
            band,
            edge,
            ..
        } = *measures;
        let answers = self.0.conflicts[at].answers;
        for (pane, [top, bottom]) in ends.into_iter().enumerate() {
            let line = |part: &str| {
                let id = ElementId::Name(format!("{part}-{pane}-{at}").into());
                div()
                    .flex()
                    .w_full()
                    .child(ConflictEdge::new(id, answers[pane]))
            };
            let room = size(widths[pane].into(), AvailableSpace::MinContent);
            placed.place(line("top"), point(starts[pane], top), room, window, cx);
            if bottom - top > edge {
                let at = point(starts[pane], bottom - edge);
                placed.place(line("bottom"), at, room, window, cx);
            }
        }
        let bands = [(0, starts[0] + widths[0]), (2, starts[2] - band)];
        for (pane, left) in bands {
            let answer = answers[pane];
            // From the pane's own lines to the result, whichever way that is.
            let mut sides = [ends[pane], ends[RESULT]];
            if pane > RESULT {
                sides.reverse();
            }
            let origin = placed.origin;
            let fill = answer_fill(answer, &cx.theme().colors);
            let joined = in_hue(
                ElementId::Name(format!("band-{pane}-{at}").into()),
                answer,
                move |band, hue| {
                    band.size_full().child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                let at = |x, y| point(x, origin.y + y);
                                let (left, right) = (bounds.left(), bounds.right());
                                let [[top, bottom], [to_top, to_bottom]] = sides;
                                let mut inside = PathBuilder::fill();
                                inside.move_to(at(left, top));
                                inside.line_to(at(right, to_top));
                                inside.line_to(at(right, to_bottom));
                                inside.line_to(at(left, bottom));
                                inside.close();
                                if let Ok(inside) = inside.build() {
                                    window.paint_path(inside, fill);
                                }
                                let half = edge / 2.;
                                let lines = [
                                    (top + half, to_top + half),
                                    (bottom - half, to_bottom - half),
                                ];
                                for (from, to) in lines {
                                    let mut line = PathBuilder::stroke(edge);
                                    line.move_to(at(left, from));
                                    line.line_to(at(right, to));
                                    if let Ok(line) = line.build() {
                                        window.paint_path(line, hue);
                                    }
                                }
                            },
                        )
                        .size_full(),
                    )
                },
                window,
                cx,
            );
            let room = size(band.into(), (measures.line).into());
            placed.place(joined, point(left, Pixels::ZERO), room, window, cx);
        }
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
        let measures = Measures::new(bounds.size.width, window, cx);
        let Measures { starts, widths, .. } = measures;
        let opening = self.0.opening.take();
        let mut cells = Cells {
            columns: self,
            measures: &measures,
            moving: None,
            made: Made::new(),
            window: &mut *window,
            cx: &mut *cx,
        };
        cells.moving = opening.as_ref().and_then(|opening| cells.moving(opening));
        let scroll = self.0.list.logical_scroll_top();
        let walks = walk(
            self.0.list.item_count(),
            (scroll.item_ix, scroll.offset_in_item),
            bounds.size.height,
            &mut cells,
        );
        let Cells {
            moving, mut made, ..
        } = cells;
        let mut placed = Placed {
            origin: bounds.origin,
            elements: Vec::new(),
        };
        let colors = &cx.theme().colors;
        let (gap, divider, app) = (
            colors.surface_panel,
            colors.border_subtle,
            colors.surface_app,
        );
        let exactly = |width: Pixels, height: Pixels| size(width.into(), height.into());

        let pane_width = bounds.size.width / 3.;
        for left in [Pixels::ZERO, pane_width * 2.] {
            // A click beside a side's lines doesn't place the cursor.
            let shield = div()
                .size_full()
                .cursor(CursorStyle::Arrow)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            let room = exactly(pane_width, bounds.size.height);
            placed.place(shield, point(left, Pixels::ZERO), room, window, cx);
        }

        let crossing = match (&moving, opening) {
            (Some(_), Some(opening)) => Some(opening),
            _ => None,
        };
        let lands_on = |row| {
            let lines = crossing.iter().flat_map(|opening| &opening.lines);
            lines.into_iter().any(|line| line.to == row)
        };
        for (pane, walk) in walks.iter().enumerate() {
            for row in walk.rows() {
                if !self.shows(row, pane) {
                    continue;
                }
                let tall = |pane| made.get(&(row, pane)).map_or(Pixels::ZERO, |it| it.1);
                let (top, natural) = (walk.top(row), tall(pane));
                let full = [0, 1, 2].map(tall).into_iter().fold(natural, Pixels::max);
                if natural < full && self.conflict_at(row).is_none() {
                    let at = point(starts[pane], top + natural);
                    let room = exactly(widths[pane], full - natural);
                    placed.place(div().size_full().bg(gap), at, room, window, cx);
                }
                let shows = pane != RESULT || !lands_on(row);
                let cell = made.get_mut(&(row, pane)).and_then(|it| it.0.take());
                if let Some(mut cell) = cell.filter(|_| shows) {
                    let at = bounds.origin + point(starts[pane], top);
                    cell.prepaint_at(at, window, cx);
                    placed.elements.push(cell);
                }
            }
        }

        let ends = walks.iter().map(Walk::ends);
        let ends = ends.reduce(|[top, bottom], ends| [top.min(ends[0]), bottom.max(ends[1])]);
        let [top, bottom] = ends.unwrap_or_default();
        for left in [pane_width, pane_width * 2.] {
            let at = point(left, top);
            let line = div().size_full().bg(divider);
            placed.place(line, at, exactly(HAIRLINE, bottom - top), window, cx);
        }

        let in_view = walks.iter().map(Walk::rows);
        let in_view = in_view.reduce(|a, b| a.start.min(b.start)..a.end.max(b.end));
        let in_view = in_view.unwrap_or_default();
        let mut results = HashMap::new();
        for (at, conflict) in self.0.conflicts.iter().enumerate() {
            let Range { start, end } = conflict.rows;
            if end <= in_view.start || start >= in_view.end {
                continue;
            }
            let ends = [0, 1, 2].map(|pane| {
                let rough = |rows| self.rough(rows, pane, &measures);
                [start, end].map(|row| walks[pane].reach(row, rough))
            });
            results.insert(at, ends[RESULT][1] - ends[RESULT][0]);
            self.frame(at, ends, &measures, &mut placed, window, cx);
        }

        if let Some((opening, moving)) = crossing.zip(moving) {
            let first = self.0.conflicts[moving.conflict].rows.start;
            let from = match opening.from {
                Pane::Ours => 0,
                Pane::Theirs => 2,
            };
            let top =
                |pane: usize, row| walks[pane].reach(row, |rows| self.rough(rows, pane, &measures));
            let landed = top(RESULT, first);
            let last = opening.lines.len().saturating_sub(1);
            for (nth, crossing) in opening.lines.into_iter().enumerate() {
                let CrossingLine {
                    from: leaves,
                    to,
                    line,
                } = crossing;
                let Some(under) = moving.tops.get(to - first - 1) else {
                    continue;
                };
                let start = point(starts[from], top(from, leaves));
                let end = point(starts[RESULT], landed + *under);
                let at = start + (end - start) * moving.progress;
                let room = size(widths[RESULT].into(), AvailableSpace::MinContent);
                // The frame shows past the first and last, which land against it.
                let behind = div()
                    .absolute()
                    .inset_0()
                    .when(nth == 0, |behind| behind.top(EDGE))
                    .when(nth == last, |behind| behind.bottom(EDGE))
                    .bg(app);
                let line = line(window, cx);
                let line = div().relative().w_full().child(behind).child(line);
                placed.place(line, at, room, window, cx);
            }
        }

        let mut drawn = self.0.state.0.borrow_mut();
        drawn.rows = walks.each_ref().map(Walk::rows);
        drawn.results = results;
        placed.elements
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::{ListAlignment, list};
    use theme::Typeset;

    use crate::{AnswerBar, AnswerButtons, DiffRow, IconName, LineKind};

    /// What each pane has on the rows of a conflict, under its bar.
    const OURS: [(LineKind, Option<usize>, &str); 2] = [
        (LineKind::Removed, None, "    size"),
        (LineKind::Added, Some(2), "    size.round()"),
    ];
    const THEIRS: [(LineKind, Option<usize>, &str); 3] = [
        (LineKind::Removed, None, "    size"),
        (LineKind::Added, Some(2), "    let size = size.max(MIN);"),
        (LineKind::Added, Some(3), "    size.round()"),
    ];

    /// A conflict in the closed panes, once ours has its `answer`.
    #[derive(IntoElement)]
    struct Sample(&'static str, Option<Answer>);

    impl RenderOnce for Sample {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            let Sample(name, ours) = self;
            let kept = window.use_keyed_state(name, cx, |_, _| {
                let list = ListState::new(6, ListAlignment::Top, Pixels::ZERO);
                (list, ClosedPanesState::default())
            });
            let (panes, state) = kept.read(cx).clone();
            let taken = ours == Some(Answer::Accepted);
            let cell = move |row: usize, pane: usize| {
                let line = |(kind, number, text)| DiffRow::new(kind, number, text).narrow(true);
                let plain = |number, text| Some(line((LineKind::Context, number, text)));
                let line = match (row, pane) {
                    (0, _) => plain(Some(1), "fn scale(base: f32) -> f32 {"),
                    (1, RESULT) => None,
                    (1, _) => {
                        let (pane, answer, arrow) = match pane {
                            0 => (Pane::Ours, ours, IconName::ChevronsRight),
                            _ => (Pane::Theirs, None, IconName::ChevronsLeft),
                        };
                        let buttons = AnswerButtons::new(format!("{name}-{pane:?}"), arrow);
                        let bar = AnswerBar::new(pane, answer, buttons);
                        return Some(bar.into_any_element());
                    }
                    (2, RESULT) if taken => plain(None, "    size.round()"),
                    (5, _) => plain(Some(3), "}"),
                    (_, 0) => OURS.get(row - 2).copied().map(line),
                    (_, 2) => THEIRS.get(row - 2).copied().map(line),
                    _ => None,
                };
                line.map(IntoElement::into_any_element)
            };
            let conflict = ClosedConflict {
                rows: 1..5,
                lines: [OURS.len(), usize::from(taken), THEIRS.len()],
                answers: [ours, None, None],
            };
            let rows = list(panes.clone(), move |row, _, _| {
                ClosedPanes::measured_row([0, 1, 2].map(|pane| cell(row, pane))).into_any_element()
            });
            let theme = cx.theme();
            div()
                .relative()
                .w(dp(900.))
                .h(dp(190.))
                .whitespace_nowrap()
                .font_family(theme.fonts.code.clone())
                .typeset(cx.density().code)
                .text_color(theme.colors.text)
                .child(rows.size_full())
                .child(ClosedPanes::new(
                    panes,
                    state,
                    vec![conflict],
                    move |row, pane, _, _| cell(row, pane),
                ))
        }
    }

    vec![
        mock::Mock::component("closed_panes", "gallery", || {
            crate::Gallery::new("Closed panes")
                .section(
                    "A conflict whose result is as tall as what went in",
                    [
                        ("Nothing yet", Sample("waiting", None).into_any_element()),
                        (
                            "Ours",
                            Sample("taken", Some(Answer::Accepted)).into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1000., 640.),
    ]
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests lay the panes out in window pixels"
)]
mod tests;
