//! The lines each side of a conflict shows: its own, marked where they differ from what both
//! sides started from, and the ones it removed from there.

use std::ops::Range;

use components::LineKind;
use model::{Conflict, ConflictSide, LineDiff, Rope, taking};

/// The sides of a conflict that can go into the result, in the order they show.
pub(crate) const SIDES: [ConflictSide; 2] = [ConflictSide::Ours, ConflictSide::Theirs];

/// A line one side of a conflict shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideLine {
    /// A line of the merged text, by index. An added one can pair with the base's line it
    /// replaced.
    Own {
        line: usize,
        added: bool,
        pair: Option<usize>,
    },
    /// A line of the base that's gone, by its index there. It can pair with the line of the
    /// merged text that replaced it.
    Removed { line: usize, pair: Option<usize> },
}

impl SideLine {
    /// How the line is marked, which it isn't once its side is `dismissed`.
    pub(crate) fn kind(self, dismissed: bool) -> LineKind {
        match self {
            _ if dismissed => LineKind::Context,
            SideLine::Own { added: false, .. } => LineKind::Context,
            SideLine::Own { .. } => LineKind::Added,
            SideLine::Removed { .. } => LineKind::Removed,
        }
    }
}

/// A conflict and what each of [`SIDES`] shows in it.
#[derive(Clone, Debug)]
pub(crate) struct SidedConflict {
    pub(crate) conflict: Conflict,
    pub(crate) sides: [Vec<SideLine>; 2],
}

/// What each side shows in each of the `conflicts` in the `merged` text. Without a `base`,
/// as when both sides added the file, no line is marked.
pub(crate) fn side_lines(
    base: Option<&str>,
    merged: &Rope,
    conflicts: &[Conflict],
) -> Vec<SidedConflict> {
    let changes = SIDES.map(|side| match base {
        Some(base) => LineDiff::new(base, &taking(merged, side)),
        None => LineDiff::default(),
    });
    // How many more lines the merged text has above a conflict than taking each side leaves.
    let mut dropped = [0; 2];
    conflicts
        .iter()
        .map(|conflict| {
            let sides = [0, 1].map(|nth| {
                let lines = conflict.side(SIDES[nth]);
                let above = dropped[nth] + lines.start - conflict.lines().start;
                dropped[nth] += conflict.lines().len() - lines.len();
                marked(&changes[nth], lines, above)
            });
            SidedConflict {
                conflict: conflict.clone(),
                sides,
            }
        })
        .collect()
}

/// The `lines` of one side as `diff` marks them, which has each of them `above` lines earlier.
fn marked(diff: &LineDiff, lines: Range<usize>, above: usize) -> Vec<SideLine> {
    let mut shown = Vec::with_capacity(lines.len());
    let mut next = lines.start;
    let plain = |line| SideLine::Own {
        line,
        added: false,
        pair: None,
    };
    let first = (diff.changes).partition_point(|change| change.new.end + above < lines.start);
    for change in &diff.changes[first..] {
        let new = change.new.start + above..change.new.end + above;
        if new.start > lines.end {
            break;
        }
        // A change can start above the conflict or run on past it, with lines that merged in
        // cleanly. The lines it removed there aren't the conflict's.
        let removed = change.old.clone().enumerate().filter_map(|(nth, line)| {
            let at = new.start + nth;
            let inside = at >= lines.start && (at < lines.end || new.end <= lines.end);
            inside.then(|| SideLine::Removed {
                line,
                pair: (at < new.end).then_some(at),
            })
        });
        let added = new.start.max(lines.start)..new.end.min(lines.end);
        shown.extend((next..added.start).map(plain));
        shown.extend(removed);
        shown.extend(added.clone().map(|line| {
            let pair = change.old.start + (line - new.start);
            SideLine::Own {
                line,
                added: true,
                pair: (pair < change.old.end).then_some(pair),
            }
        }));
        next = added.end;
    }
    shown.extend((next..lines.end).map(plain));
    shown
}

#[cfg(test)]
mod tests;
