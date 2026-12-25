//! Lines up each side of a conflicted file with the merged text, row by row, for showing the
//! three side by side: ours, the result, theirs.

use std::ops::Range;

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
    /// The rows each conflict takes, its bar first.
    pub(crate) bands: Vec<Range<usize>>,
}

/// A row of a conflict in the three panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InBand {
    /// The `conflict`th that shows.
    pub(crate) conflict: usize,
    /// How far under the conflict's bar the row is, which the lines start 1 under.
    pub(crate) down: usize,
    /// Whether it's the conflict's last row.
    pub(crate) last: bool,
}

impl Panes {
    /// Lines up each side's file with the `text` and the `conflicts` that show in it. A conflict
    /// is a bar over a band as tall as the longest of its sides and its result, each from the
    /// band's top. `added` says which of the text's lines to mark as added.
    pub(crate) fn new(
        text: &Rope,
        conflicts: &[SidedConflict],
        sides: &[SideFile; 2],
        added: impl Fn(usize) -> bool,
    ) -> Self {
        // A text that ends in a line break has an empty last line, which the cursor can sit on
        // and no side has.
        let count = text.len_lines();
        let ends_empty = text.line(count - 1).len_bytes() == 0;
        let lines = if ends_empty { count - 1 } else { count };

        let mut panes = Self::default();
        // Where each side is in the merged text as taking that side leaves it, and whether what
        // it has alone before there still needs its rows.
        let mut at = [0; 2];
        let mut waits = [true; 2];
        let mut conflicts = conflicts.iter().enumerate().peekable();
        let mut line = 0;
        loop {
            panes.push_alone([0, 1].map(|side| match waits[side] {
                true => sides[side].alone_before(at[side]),
                false => 0..0,
            }));
            if let Some((index, sided)) =
                conflicts.next_if(|(_, it)| it.framed.result.start == line)
            {
                panes.push_band(index, sided);
                for side in [0, 1] {
                    let taken = sided.framed.conflict.side(SIDES[side]).len();
                    at[side] += taken;
                    waits[side] = taken > 0;
                }
                line = sided.framed.lines.end;
            } else if line < lines {
                let side = |side: usize| {
                    let line = sides[side].paired(at[side]);
                    line.map_or(SideCell::Gap, SideCell::Line)
                };
                panes.push(text_line(line, added(line)), [side(0), side(1)]);
                at = [at[0] + 1, at[1] + 1];
                waits = [true; 2];
                line += 1;
            } else {
                break;
            }
        }
        // Unless a conflict covers that line too.
        if ends_empty && line <= lines {
            panes.push(text_line(lines, false), [SideCell::Gap; 2]);
        }
        panes
    }

    /// The conflict the `index`th row is in, if it's in one.
    pub(crate) fn in_band(&self, index: usize) -> Option<InBand> {
        let conflict = self.bands.partition_point(|rows| rows.end <= index);
        let rows = self.bands.get(conflict)?;
        rows.contains(&index).then(|| InBand {
            conflict,
            down: index - rows.start,
            last: index + 1 == rows.end,
        })
    }

    fn push(&mut self, row: Row, sides: [SideCell; 2]) {
        self.rows.push(row);
        self.sides.push(sides);
    }

    /// Pushes a row for each line the sides have `alone`, from the top on both.
    fn push_alone(&mut self, alone: [Range<usize>; 2]) {
        for nth in 0..alone[0].len().max(alone[1].len()) {
            let side = |side: usize| {
                let line = alone[side].clone().nth(nth);
                line.map_or(SideCell::Gap, SideCell::Line)
            };
            self.push(Row::Gap, [side(0), side(1)]);
        }
    }

    fn push_band(&mut self, conflict: usize, SidedConflict { framed, sides, .. }: &SidedConflict) {
        let start = self.rows.len();
        self.push(Row::Bar { conflict }, [SideCell::Gap; 2]);
        let blank = framed.blank.then_some(framed.lines.start);
        let result: Vec<_> = framed.result.clone().chain(blank).collect();
        let tallest = sides[0].len().max(sides[1].len());
        let tallest = tallest.max(framed.result_lines());
        for nth in 0..tallest.max(1) {
            let side = |side: usize| {
                let line = sides[side].get(nth).copied();
                line.map_or(SideCell::Gap, SideCell::Conflict)
            };
            let row = match result.get(nth) {
                Some(line) => text_line(*line, false),
                None => Row::Band {
                    conflict,
                    nth: nth - result.len(),
                },
            };
            self.push(row, [side(0), side(1)]);
        }
        self.bands.push(start..self.rows.len());
    }
}

fn text_line(line: usize, added: bool) -> Row {
    Row::Line {
        line,
        added,
        pair: None,
    }
}

#[cfg(test)]
mod tests;
