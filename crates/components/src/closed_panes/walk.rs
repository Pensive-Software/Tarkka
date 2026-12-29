//! Where each row of the panes goes when every pane is as tall as its own lines. They're level
//! at one row in view, and from there each goes its own way up and down.

use std::ops::Range;

use gpui::Pixels;

/// How tall rows are, asked for one at a time since each may have to be laid out.
pub(super) trait Heights {
    /// How tall `row` is where it takes the most room.
    fn full(&mut self, row: usize) -> Pixels;

    /// How tall `row` is in `pane`, which is never more than in full.
    fn own(&mut self, row: usize, pane: usize) -> Pixels;

    /// The closest whole pixel of the display to `y`.
    fn snap(&self, y: Pixels) -> Pixels;
}

/// The rows of one pane that reach into view.
#[derive(Debug, PartialEq)]
pub(super) struct Walk {
    first: usize,
    /// Where each row starts, then where the last one ends.
    tops: Vec<Pixels>,
}

impl Walk {
    pub fn rows(&self) -> Range<usize> {
        self.first..self.first + self.tops.len() - 1
    }

    pub fn top(&self, row: usize) -> Pixels {
        self.tops[row - self.first]
    }

    /// Where the rows start and end.
    pub fn ends(&self) -> [Pixels; 2] {
        [self.tops[0], self.tops[self.tops.len() - 1]]
    }

    /// Where `row` starts, taking rows out of view to be as tall as `rough` says they are
    /// together.
    pub fn reach(&self, row: usize, rough: impl Fn(Range<usize>) -> Pixels) -> Pixels {
        let rows = self.rows();
        if row < rows.start {
            self.tops[0] - rough(row..rows.start)
        } else if row > rows.end {
            self.ends()[1] + rough(rows.end..row)
        } else {
            self.top(row)
        }
    }
}

/// Each pane's rows, of `count`, in a view `view` tall that's scrolled `past` its `top` row, where
/// every row counts in full. The panes are level a third of the way down, or higher up until
/// that much is scrolled, so all three start at the top of the file.
pub(super) fn walk(
    count: usize,
    (top, past): (usize, Pixels),
    view: Pixels,
    heights: &mut impl Heights,
) -> [Walk; 3] {
    let top = top.min(count);
    let mut scrolled = past;
    let mut row = top;
    while row > 0 && scrolled < view / 3. {
        row -= 1;
        scrolled += heights.full(row);
    }
    let level = scrolled.min(view / 3.);
    let (mut row, mut into) = (top, past + level);
    while row < count && into >= heights.full(row) {
        into -= heights.full(row);
        row += 1;
    }
    [0, 1, 2].map(|pane| {
        // A pane with less on the row waits with its end there while the others pass.
        let held = match row < count {
            true => into.min(heights.own(row, pane)),
            false => Pixels::ZERO,
        };
        // If the rows started on half a pixel of the display, one row's end and the next one's
        // start could round to different pixels, which would leave a gap or an overlap.
        let start = heights.snap(level - held);
        let mut tops = Vec::new();
        let (mut first, mut y) = (row, start);
        while first > 0 && y > Pixels::ZERO {
            first -= 1;
            y -= heights.own(first, pane);
            tops.push(y);
        }
        tops.reverse();
        tops.push(start);
        y = start;
        for row in row..count {
            if y >= view {
                break;
            }
            y += heights.own(row, pane);
            tops.push(y);
        }
        Walk { first, tops }
    })
}

#[cfg(test)]
mod tests;
