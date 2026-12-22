//! Lines up each side of a conflicted file with the merged text, row by row, for showing the
//! three side by side: ours, the result, theirs.

use std::ops::Range;

use model::{ConflictSide, LineDiff, Rope, taking};

use super::{
    rows::Row,
    side_lines::{SIDES, SideLine, SidedConflict},
};

/// What one side's pane shows on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideCell {
    /// Nothing, where the side has no line for what the others show.
    Gap,
    /// A line of the side's own file.
    Line(usize),
    /// A line of a conflict's side. Its own come from the merged text, which is what accepting
    /// the side takes, numbered as the side's file has them when that's known.
    Conflict {
        line: SideLine,
        number: Option<usize>,
    },
}

/// The rows of the three panes: the result's in `rows`, and beside each one what ours and theirs
/// show on it.
#[derive(Default)]
pub(crate) struct Panes {
    pub(crate) rows: Vec<Row>,
    pub(crate) sides: Vec<[SideCell; 2]>,
}

impl Panes {
    /// Lines up `ours` and `theirs`, each side's whole file, with the `merged` text and the
    /// `conflicts` in it. A conflict is a band as tall as its longer side, with each side's lines
    /// from its top. `added` says which of the merged lines to mark as added.
    pub(crate) fn new(
        merged: &Rope,
        conflicts: &[SidedConflict],
        [ours, theirs]: [&str; 2],
        added: impl Fn(usize) -> bool,
    ) -> Self {
        let sides = [
            SideLines::new(ours, merged, ConflictSide::Ours),
            SideLines::new(theirs, merged, ConflictSide::Theirs),
        ];
        // A text that ends in a line break has an empty last line, which the cursor can sit on
        // and no side has.
        let count = merged.len_lines();
        let ends_empty = merged.line(count - 1).len_bytes() == 0;
        let lines = if ends_empty { count - 1 } else { count };

        let mut panes = Self::default();
        // Where each side is in the merged text as taking that side leaves it.
        let mut at = [0; 2];
        let mut conflicts = conflicts.iter().enumerate().peekable();
        let mut line = 0;
        while line < lines {
            panes.push_alone(&sides, at);
            let cell = |side: usize, nth: usize| sides[side].paired(at[side] + nth);
            match conflicts.next_if(|(_, it)| it.conflict.lines().start == line) {
                Some((
                    index,
                    SidedConflict {
                        conflict,
                        sides: shown,
                    },
                )) => {
                    let parts = SIDES.map(|it| conflict.side(it));
                    for nth in 0..shown[0].len().max(shown[1].len()).max(1) {
                        let side = |side: usize| {
                            let Some(&line) = shown[side].get(nth) else {
                                return SideCell::Gap;
                            };
                            let number = match line {
                                SideLine::Own { line, .. } => cell(side, line - parts[side].start),
                                SideLine::Removed { .. } => None,
                            };
                            SideCell::Conflict { line, number }
                        };
                        let band = Row::Band {
                            conflict: index,
                            nth,
                        };
                        panes.push(band, [side(0), side(1)]);
                    }
                    at = [at[0] + parts[0].len(), at[1] + parts[1].len()];
                    line = conflict.lines().end;
                }
                None => {
                    let side = |side| cell(side, 0).map_or(SideCell::Gap, SideCell::Line);
                    let row = Row::Line {
                        line,
                        added: added(line),
                        pair: None,
                    };
                    panes.push(row, [side(0), side(1)]);
                    at = [at[0] + 1, at[1] + 1];
                    line += 1;
                }
            }
        }
        panes.push_alone(&sides, at);
        if ends_empty {
            let last = Row::Line {
                line: lines,
                added: false,
                pair: None,
            };
            panes.push(last, [SideCell::Gap; 2]);
        }
        panes
    }

    fn push(&mut self, row: Row, sides: [SideCell; 2]) {
        self.rows.push(row);
        self.sides.push(sides);
    }

    /// Pushes a row for each line the sides have alone before where each is `at`, from the top
    /// on both.
    fn push_alone(&mut self, sides: &[SideLines; 2], at: [usize; 2]) {
        let alone = [sides[0].alone_before(at[0]), sides[1].alone_before(at[1])];
        for nth in 0..alone[0].len().max(alone[1].len()) {
            let side = |side: usize| {
                let line = alone[side].clone().nth(nth);
                line.map_or(SideCell::Gap, SideCell::Line)
            };
            self.push(Row::Gap, [side(0), side(1)]);
        }
    }
}

/// How one side's file differs from the merged text as taking that side everywhere leaves it,
/// which is the side's file plus what merged in cleanly from the other.
struct SideLines(LineDiff);

impl SideLines {
    fn new(side: &str, merged: &Rope, which: ConflictSide) -> Self {
        Self(LineDiff::new(side, &taking(merged, which)))
    }

    /// The side's line beside line `at` of the merged text taking this side, if it has one.
    fn paired(&self, at: usize) -> Option<usize> {
        let changes = &self.0.changes;
        let after = changes.partition_point(|change| change.new.start <= at);
        let Some(change) = after.checked_sub(1).map(|last| &changes[last]) else {
            return Some(at);
        };
        if at < change.new.end {
            let side = change.old.start + (at - change.new.start);
            (side < change.old.end).then_some(side)
        } else {
            Some(at - change.new.end + change.old.end)
        }
    }

    /// The side's lines that nothing in the merged text is beside, which come before line `at`
    /// of it.
    fn alone_before(&self, at: usize) -> Range<usize> {
        let changes = &self.0.changes;
        let ends_here = changes.partition_point(|change| change.new.end < at);
        match changes.get(ends_here) {
            Some(change) if change.new.end == at => {
                change.old.start + change.new.len().min(change.old.len())..change.old.end
            }
            _ => 0..0,
        }
    }
}

#[cfg(test)]
mod tests;
