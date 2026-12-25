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
    /// A line one side of a conflict shows, the `conflict`th that does. It's `live` when `line`
    /// counts the text's lines, and otherwise counts them with no conflict settled.
    Sided {
        line: SideLine,
        live: bool,
        conflict: usize,
        side: ConflictSide,
    },
    /// The label over a side of a conflict, where the marker line that starts the side is.
    SideLabel { conflict: usize, side: ConflictSide },
    /// The edge under a conflict, whose last side is `side`.
    ConflictEnd { conflict: usize, side: ConflictSide },
    /// In the three panes, a row the result has no line on, beside one a side has alone.
    Gap,
    /// In the three panes, the bar over a conflict.
    Bar { conflict: usize },
    /// In the three panes, the `nth` row under a conflict's bar, where the text has no line.
    Band { conflict: usize, nth: usize },
}

impl Row {
    /// The text line a cursor can sit on, if the row is one.
    pub(crate) fn text_line(&self) -> Option<usize> {
        match self {
            Row::Line { line, .. }
            | Row::Sided {
                line: SideLine::Own { line, .. },
                live: true,
                ..
            } => Some(*line),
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
                    | Row::Gap
                    | Row::Band { .. }
            )
        };
        (line(self) && line(other)) || std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// The rows for a text of `line_count` lines whose changes are `diff`. In Changes mode, lines in
/// `revealed` and the cursor's line stay unfolded too. The diff may lag the text, so its ranges
/// are clamped to it. Outside Plain mode, each of the `conflicts` shows as its sides, which never
/// fold.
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
        .chain(conflicts.iter().map(|it| {
            // One that left nothing shows over the line after it.
            let lines = &it.framed.lines;
            lines.start..lines.end.max(lines.start + 1)
        }))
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
        let old = change.old.clone().enumerate();
        for (offset, line) in old.filter(|_| !in_conflict(conflicts, new.start)) {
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

/// Whether the sides of a conflict stand in for what the diff removed before `line` of the text:
/// inside one, or where a settled one starts or ends.
fn in_conflict(conflicts: &[SidedConflict], line: usize) -> bool {
    conflicts.iter().any(|it| {
        let Range { start, end } = it.framed.lines;
        match it.framed.landed {
            Some(_) => (start..=end).contains(&line),
            None => start < line && line < end,
        }
    })
}

/// Puts each conflict's sides in place of its lines.
fn frame_conflicts(rows: Vec<Row>, conflicts: &[SidedConflict]) -> Vec<Row> {
    let mut framed = Vec::with_capacity(rows.len());
    let mut conflicts = conflicts.iter().enumerate().peekable();
    let mut covered = 0;
    for row in rows {
        if let Row::Line { line, .. } = row {
            while let Some((index, sided)) =
                conflicts.next_if(|(_, it)| it.framed.lines.start <= line)
            {
                push_sides(&mut framed, index, sided);
                covered = sided.framed.lines.end;
            }
            if line < covered {
                continue;
            }
        }
        framed.push(row);
    }
    for (index, sided) in conflicts {
        push_sides(&mut framed, index, sided);
    }
    framed
}

/// Pushes the `index`th conflict as its sides: a label over each one, its lines, and an edge under
/// the last, all under the empty line to type on when it shows one. Once it's settled, the sides go
/// in the order their lines have in the text.
fn push_sides(rows: &mut Vec<Row>, index: usize, sided: &SidedConflict) {
    let SidedConflict {
        framed,
        sides,
        kept,
    } = sided;
    let conflict = &framed.conflict;
    if framed.blank {
        rows.push(Row::Line {
            line: framed.lines.start,
            added: false,
            pair: None,
        });
    }
    let (ours, base, theirs) = (ConflictSide::Ours, ConflictSide::Base, ConflictSide::Theirs);
    let order = match &framed.landed {
        None if conflict.marker(base).is_some() => vec![ours, base, theirs],
        Some([Some(ours_at), Some(theirs_at)]) if theirs_at.start < ours_at.start => {
            vec![theirs, ours]
        }
        _ => vec![ours, theirs],
    };
    let last = order[order.len() - 1];
    for side in order {
        rows.push(Row::SideLabel {
            conflict: index,
            side,
        });
        let line = |live| {
            move |line| Row::Sided {
                line,
                live,
                conflict: index,
                side,
            }
        };
        let Some(nth) = SIDES.iter().position(|it| *it == side) else {
            let lines = conflict.side(side).map(|line| {
                let line = line - conflict.lines().start + framed.lines.start;
                SideLine::plain(line)
            });
            rows.extend(lines.map(line(true)));
            continue;
        };
        // Its label says that it deleted the file, in place of every line.
        if !framed.in_text && conflict.side(side).is_empty() {
            continue;
        }
        match &kept[nth] {
            Some(kept) => rows.extend(kept.iter().copied().map(line(true))),
            None => rows.extend(sides[nth].iter().copied().map(line(false))),
        }
    }
    rows.push(Row::ConflictEnd {
        conflict: index,
        side: last,
    });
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
