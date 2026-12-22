//! A result opening or closing to fit what an answer changed in it, and the lines that cross
//! from a side into it as it does.

use std::ops::Range;

use gpui::{
    Animation, AnyElement, App, AvailableSpace, ElementId, Pixels, Window, div, ease_out_quint,
    point, prelude::*, size,
};
use theme::ActiveTheme;

use super::{ClosedPanesState, Drawing, RESULT, cells::Cells, layout::Layout, walk::Walk};
use crate::{Animate, Pane, PaneRow, conflict_row::EDGE};

/// A result with more lines than this opens at once, since each one is laid out as it moves.
const MOST_MOVING: usize = 200;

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

impl Opening {
    /// Draws nothing, and keeps how far the opening is in `state` for the panes to read.
    /// Animating them would put them under another id while it lasts, which starts every other
    /// animation in them over.
    pub(super) fn clock(&self, state: ClosedPanesState) -> impl IntoElement {
        let slide = Animation::new(PaneRow::SLIDE).with_easing(ease_out_quint());
        let id = ElementId::NamedInteger("opening".into(), self.nth as u64);
        div().absolute().animate(id, slide, move |clock, delta| {
            state.0.borrow_mut().progress = delta;
            clock
        })
    }
}

/// The result of one conflict on its way to fitting its lines.
pub(super) struct Moving {
    pub conflict: usize,
    from: Pane,
    lines: Vec<CrossingLine>,
    /// Where each line starts under the conflict's top once it's there.
    tops: Vec<Pixels>,
    /// How tall it ends up, and how tall it is now.
    whole: Pixels,
    shown: Pixels,
    progress: f32,
}

impl Moving {
    /// How far `opening` is, from how tall the panes last drew the result.
    pub fn new(opening: Opening, state: &ClosedPanesState, cells: &mut Cells) -> Option<Self> {
        let layout = cells.layout;
        let conflict = layout.conflicts.get(opening.conflict)?;
        if conflict.lines[RESULT] > MOST_MOVING {
            return None;
        }
        let (from, progress) = {
            let mut drawn = state.0.borrow_mut();
            let last = drawn.results.get(&opening.conflict).copied();
            let from = match drawn.opening {
                Some((nth, from)) if nth == opening.nth => from,
                _ => last.unwrap_or(layout.edge),
            };
            drawn.opening = Some((opening.nth, from));
            (from, drawn.progress)
        };
        let mut whole = Pixels::ZERO;
        let first = conflict.rows.start + 1;
        let tops = (first..first + conflict.lines[RESULT]).map(|row| {
            let top = whole;
            whole += cells.natural(row, RESULT);
            top
        });
        let tops = tops.collect();
        let whole = whole.max(layout.edge);
        Some(Self {
            conflict: opening.conflict,
            from: opening.from,
            lines: opening.lines,
            tops,
            whole,
            shown: from + (whole - from) * progress,
            progress,
        })
    }

    /// How much shows of what the result has on `row`, one of the conflict's `rows`, that's
    /// `natural` tall.
    pub fn height(&self, row: usize, rows: &Range<usize>, natural: Pixels) -> Pixels {
        let line = (row - rows.start).checked_sub(1);
        let shown = match line.and_then(|line| self.tops.get(line)) {
            Some(top) => (self.shown - *top).clamp(Pixels::ZERO, natural),
            None => natural,
        };
        // What it hasn't closed over yet goes under its lines.
        match row + 1 == rows.end {
            true => shown + (self.shown - self.whole).max(Pixels::ZERO),
            false => shown,
        }
    }

    /// Whether a line has yet to land on `row` of the result.
    pub fn lands_on(&self, row: usize) -> bool {
        self.lines.iter().any(|line| line.to == row)
    }

    /// Places each line where it is on its way.
    pub fn place(self, walks: &[Walk; 3], layout: &Layout, drawing: &mut Drawing) {
        let app = drawing.cx.theme().colors.surface_app;
        let first = layout.conflicts[self.conflict].rows.start;
        let from = match self.from {
            Pane::Ours => 0,
            Pane::Theirs => 2,
        };
        let landed = layout.top(walks, RESULT, first);
        let last = self.lines.len().saturating_sub(1);
        for (nth, crossing) in self.lines.into_iter().enumerate() {
            let Some(under) = self.tops.get(crossing.to - first - 1) else {
                continue;
            };
            let leaves = layout.top(walks, from, crossing.from);
            let start = point(layout.starts[from], leaves);
            let end = point(layout.starts[RESULT], landed + *under);
            let at = start + (end - start) * self.progress;
            let room = size(layout.widths[RESULT].into(), AvailableSpace::MinContent);
            // The frame shows past the first and last, which land against it.
            let behind = div()
                .absolute()
                .inset_0()
                .when(nth == 0, |behind| behind.top(EDGE))
                .when(nth == last, |behind| behind.bottom(EDGE))
                .bg(app);
            let line = (crossing.line)(drawing.window, drawing.cx);
            let line = div().relative().w_full().child(behind).child(line);
            drawing.place(line, at, room);
        }
    }
}
