//! The rows the editor shows in each mode: the text's lines, the removed lines between them,
//! folds over unchanged lines, and each conflict as its sides.

use std::ops::Range;

use components::IconName;
use model::{ConflictSide, LineDiff};
use strum::VariantArray;

use super::side_lines::{SIDES, SideLine, SidedConflict};

/// Unchanged lines kept around each change in Changes mode.
const CONTEXT: usize = 3;
/// Lines a fold's up or down button shows.
pub(crate) const STEP: usize = 20;

/// How much of a file the editor shows, and whether it marks the diff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, VariantArray)]
pub enum Mode {
    /// The changes with a few lines around each, and the rest folded.
    #[default]
    Changes,
    /// The whole file with the diff marked.
    File,
    /// The whole file with no marks.
    Plain,
}

impl Mode {
    pub(crate) fn icon(self) -> IconName {
        match self {
            Mode::Changes => IconName::FoldVertical,
            Mode::File => IconName::FileDiff,
            Mode::Plain => IconName::FileText,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Mode::Changes => "Changes",
            Mode::File => "File",
            Mode::Plain => "Plain",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// A line of the text, by index. An added line can pair with the removed line it replaced,
    /// for marking the words that changed.
    Line {
        line: usize,
        added: bool,
        pair: Option<usize>,
    },
    /// A line of the committed text that's gone, by its index there.
    Removed { line: usize, pair: Option<usize> },
    /// Unchanged lines that are hidden. `down` shows them from the top, growing what's above, and
    /// `up` from the bottom, growing what's below.
    Fold {
        lines: Range<usize>,
        down: bool,
        up: bool,
    },
    /// A line of the text on one side of a conflict, the `conflict`th in the text. An added one
    /// can pair with the line it replaced in what both sides started from.
    Sided {
        line: usize,
        conflict: usize,
        side: ConflictSide,
        added: bool,
        pair: Option<usize>,
    },
    /// A line a side of a conflict removed from what both sides started from, by its index there.
    SideRemoved {
        line: usize,
        conflict: usize,
        side: ConflictSide,
        pair: Option<usize>,
    },
    /// The label over a side of a conflict, where the marker line that starts the side is.
    SideLabel { conflict: usize, side: ConflictSide },
    /// The edge under a conflict, where its closing marker line is.
    ConflictEnd,
    /// In the three panes, a row the result has no line on, beside one a side has alone.
    Gap,
    /// In the three panes, the `nth` row of an unsettled conflict, which the result shows as a
    /// band in place of its lines.
    Band { conflict: usize, nth: usize },
}

impl Row {
    fn on_side(line: SideLine, conflict: usize, side: ConflictSide) -> Self {
        match line {
            SideLine::Own { line, added, pair } => Row::Sided {
                line,
                conflict,
                side,
                added,
                pair,
            },
            SideLine::Removed { line, pair } => Row::SideRemoved {
                line,
                conflict,
                side,
                pair,
            },
        }
    }

    /// The text line a cursor can sit on, if the row is one.
    pub(crate) fn text_line(&self) -> Option<usize> {
        match self {
            Row::Line { line, .. } | Row::Sided { line, .. } => Some(*line),
            _ => None,
        }
    }

    /// Whether `other` is as tall, so the list needn't measure again when it takes this one's
    /// place.
    pub(crate) fn as_tall_as(&self, other: &Row) -> bool {
        let line = |row: &Row| {
            matches!(
                row,
                Row::Line { .. }
                    | Row::Removed { .. }
                    | Row::Sided { .. }
                    | Row::SideRemoved { .. }
                    | Row::Gap
                    | Row::Band { .. }
            )
        };
        (line(self) && line(other)) || std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// The rows for a text of `line_count` lines whose changes are `diff`. In Changes mode, lines in
/// `revealed` and the cursor's line stay unfolded too. The diff may lag the text, so its ranges
/// are clamped to it. Outside Plain mode, each of the text's `conflicts` shows as its sides, which
/// never fold.
pub(crate) fn rows(
    diff: &LineDiff,
    line_count: usize,
    mode: Mode,
    revealed: &[Range<usize>],
    cursor: Option<usize>,
    conflicts: &[SidedConflict],
) -> Vec<Row> {
    let unchanged = |line| Row::Line {
        line,
        added: false,
        pair: None,
    };
    if mode == Mode::Plain {
        return (0..line_count).map(unchanged).collect();
    }
    let unfolded: Vec<_> = revealed
        .iter()
        .cloned()
        .chain(conflicts.iter().map(|it| it.conflict.lines()))
        .collect();
    let revealed = unfolded.as_slice();
    let mut rows = Vec::new();
    let mut next = 0;
    let changes: Vec<_> = diff
        .changes
        .iter()
        .filter(|change| change.new.start <= line_count)
        .collect();
    for (index, change) in changes.iter().enumerate() {
        let new = change.new.start..change.new.end.min(line_count);
        let gap = next..new.start;
        let shown = Shown {
            first: index == 0,
            last: false,
            mode,
            revealed,
            cursor,
        };
        unchanged_run(&mut rows, gap, &shown);
        for (offset, line) in change.old.clone().enumerate() {
            rows.push(Row::Removed {
                line,
                pair: (offset < new.len()).then(|| new.start + offset),
            });
        }
        for (offset, line) in new.clone().enumerate() {
            rows.push(Row::Line {
                line,
                added: true,
                pair: (offset < change.old.len()).then(|| change.old.start + offset),
            });
        }
        next = new.end;
    }
    let shown = Shown {
        first: changes.is_empty(),
        last: true,
        mode,
        revealed,
        cursor,
    };
    unchanged_run(&mut rows, next..line_count, &shown);
    frame_conflicts(rows, conflicts)
}

/// Turns the lines of each conflict into its sides: a label where each marker line is, the
/// sides' lines between them, and an edge where the closing marker is. What the diff removed
/// inside a conflict doesn't show, since the sides are what there is to read.
fn frame_conflicts(rows: Vec<Row>, conflicts: &[SidedConflict]) -> Vec<Row> {
    if conflicts.is_empty() {
        return rows;
    }
    let mut framed = Vec::with_capacity(rows.len());
    let mut index = 0;
    let mut inside = false;
    for row in rows {
        let line = match row {
            Row::Line { line, .. } => line,
            Row::Removed { .. } if inside => continue,
            row => {
                framed.push(row);
                continue;
            }
        };
        while conflicts
            .get(index)
            .is_some_and(|it| it.conflict.lines().end <= line)
        {
            index += 1;
        }
        let Some(SidedConflict { conflict, sides }) = conflicts
            .get(index)
            .filter(|it| it.conflict.lines().contains(&line))
        else {
            framed.push(row);
            continue;
        };
        inside = line != conflict.end();
        match (conflict.side_of(line), conflict.marker_of(line)) {
            (Some(side @ ConflictSide::Base), _) => framed.push(Row::Sided {
                line,
                conflict: index,
                side,
                added: false,
                pair: None,
            }),
            // Its lines are pushed with its label, among the ones it removed.
            (Some(_), _) => {}
            (None, Some(side)) => {
                framed.push(Row::SideLabel {
                    conflict: index,
                    side,
                });
                if let Some(nth) = SIDES.iter().position(|it| *it == side) {
                    let lines = sides[nth].iter();
                    framed.extend(lines.map(|line| Row::on_side(*line, index, side)));
                }
            }
            (None, None) => framed.push(Row::ConflictEnd),
        }
    }
    framed
}

/// Which unchanged lines in a run show.
struct Shown<'a> {
    /// The run starts the file, where there's no change above to keep context for.
    first: bool,
    /// The run ends the file.
    last: bool,
    mode: Mode,
    revealed: &'a [Range<usize>],
    cursor: Option<usize>,
}

/// Pushes the unchanged lines in `run`. In Changes mode, only the context next to a change,
/// revealed lines and the cursor's line show, and the rest fold.
fn unchanged_run(rows: &mut Vec<Row>, run: Range<usize>, shown: &Shown) {
    let Shown { first, last, .. } = *shown;
    let shown = |line: usize| {
        shown.mode == Mode::File
            || (!first && line < run.start + CONTEXT)
            || (!last && line + CONTEXT >= run.end)
            || shown.revealed.iter().any(|range| range.contains(&line))
            || shown.cursor == Some(line)
    };
    let mut line = run.start;
    while line < run.end {
        if shown(line) {
            rows.push(Row::Line {
                line,
                added: false,
                pair: None,
            });
            line += 1;
            continue;
        }
        let start = line;
        while line < run.end && !shown(line) {
            line += 1;
        }
        let long = line - start > STEP;
        rows.push(Row::Fold {
            lines: start..line,
            down: long && !(first && start == run.start),
            up: long && !(last && line == run.end),
        });
    }
}

#[cfg(test)]
mod tests;
