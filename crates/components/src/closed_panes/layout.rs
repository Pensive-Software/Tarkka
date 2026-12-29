//! Where things are in the panes: how wide each pane is, which rows it has something on, and
//! where a row starts in it.

use std::ops::Range;

use gpui::{App, Pixels, Window};
use theme::{ActiveTheme, HAIRLINE};

use super::{ClosedConflict, ClosedPanes, RESULT, walk::Walk};
use crate::conflict_row::EDGE;

pub(super) struct Layout<'a> {
    pub conflicts: &'a [ClosedConflict],
    /// A third of the width, which a pane shares with its divider and its band.
    pub third: Pixels,
    /// Where each pane's cells start, and how wide they are.
    pub starts: [Pixels; 3],
    pub widths: [Pixels; 3],
    pub band: Pixels,
    pub edge: Pixels,
    pub line: Pixels,
    bar: Pixels,
}

impl<'a> Layout<'a> {
    pub fn new(conflicts: &'a [ClosedConflict], width: Pixels, window: &Window, cx: &App) -> Self {
        let rem = window.rem_size();
        let band = ClosedPanes::BAND.to_pixels(rem);
        let third = width / 3.;
        Self {
            conflicts,
            third,
            starts: [Pixels::ZERO, third + HAIRLINE, third * 2. + band],
            widths: [third - band, third - HAIRLINE, third - band],
            band,
            edge: window.pixel_snap(EDGE.to_pixels(rem)),
            line: cx.density().code.height_of_lines(1, window),
            bar: cx.density().row_height.to_pixels(rem),
        }
    }

    /// The conflict `row` is in, by where it is among them.
    pub fn conflict_at(&self, row: usize) -> Option<usize> {
        let conflicts = self.conflicts;
        let at = conflicts.partition_point(|conflict| conflict.rows.end <= row);
        conflicts.get(at)?.rows.contains(&row).then_some(at)
    }

    /// Whether `pane` has anything on `row`, which in a conflict it has only down to its last
    /// line there.
    pub fn shows(&self, row: usize, pane: usize) -> bool {
        let Some(at) = self.conflict_at(row) else {
            return true;
        };
        let conflict = &self.conflicts[at];
        match row - conflict.rows.start {
            0 => pane != RESULT || conflict.result_bar,
            nth => nth <= conflict.lines[pane],
        }
    }

    /// Where `row` starts in `pane`, which is about right for one out of view.
    pub fn top(&self, walks: &[Walk; 3], pane: usize, row: usize) -> Pixels {
        walks[pane].reach(row, |rows| self.rough(rows, pane))
    }

    /// About how tall `rows` are together in `pane`, without laying them out.
    fn rough(&self, rows: Range<usize>, pane: usize) -> Pixels {
        let overlap = |a: &Range<usize>, b: &Range<usize>| {
            a.end.min(b.end).saturating_sub(a.start.max(b.start))
        };
        let conflicts = self.conflicts;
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
                    RESULT if conflict.result_bar => self.bar,
                    RESULT if conflict.lines[RESULT] == 0 => self.edge,
                    RESULT => Pixels::ZERO,
                    _ => self.bar,
                };
            }
        }
        tops + self.line * lines as f32
    }
}
