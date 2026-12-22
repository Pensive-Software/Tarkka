//! Lines up each side of a conflicted file with the merged text, row by row, for showing the
//! three side by side: ours, the result, theirs.

use model::Rope;

use super::{
    rows::Row,
    side_lines::{SIDES, SideFile, SideLine, SidedConflict},
};

/// What one side's pane shows on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideCell {
    /// Nothing, where the side has no line for what the others show.
    Gap,
    /// A line of the side's own file.
    Line(usize),
    /// A line of a conflict's side.
    Conflict(SideLine),
}

/// The rows of the three panes: the result's in `rows`, and beside each one what ours and theirs
/// show on it.
#[derive(Default)]
pub(crate) struct Panes {
    pub(crate) rows: Vec<Row>,
    pub(crate) sides: Vec<[SideCell; 2]>,
}

impl Panes {
    /// Lines up each side's file with the `merged` text and the `conflicts` in it. A conflict is a
    /// band as tall as its longer side, with each side's lines from its top. `added` says which of
    /// the merged lines to mark as added.
    pub(crate) fn new(
        merged: &Rope,
        conflicts: &[SidedConflict],
        sides: &[SideFile; 2],
        added: impl Fn(usize) -> bool,
    ) -> Self {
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
            panes.push_alone(sides, at);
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
                            let line = shown[side].get(nth).copied();
                            line.map_or(SideCell::Gap, SideCell::Conflict)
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
        panes.push_alone(sides, at);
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
    fn push_alone(&mut self, sides: &[SideFile; 2], at: [usize; 2]) {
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

#[cfg(test)]
mod tests;
