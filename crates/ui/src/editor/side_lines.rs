//! The lines each side of a conflict shows: its own, marked where they differ from what both
//! sides started from, and the ones it removed from there.

use std::ops::Range;

use components::LineKind;
use model::{ChangedLines, ConflictSide, LineDiff, Rope, taking};

use super::conflicts::Framed;

/// The sides of a conflict that can go into the result, in the order they show.
pub(crate) const SIDES: [ConflictSide; 2] = [ConflictSide::Ours, ConflictSide::Theirs];

/// A line one side of a conflict shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideLine {
    /// A line of the text, by index, and in the side's file when it has it. An added one can
    /// pair with the base's line it replaced.
    Own {
        line: usize,
        in_file: Option<usize>,
        added: bool,
        pair: Option<usize>,
    },
    /// A line of the base that's gone, by its index there. It can pair with the line of the text
    /// that replaced it.
    Removed { line: usize, pair: Option<usize> },
}

impl SideLine {
    /// Line `line` of the text, unmarked.
    pub(crate) fn plain(line: usize) -> Self {
        SideLine::Own {
            line,
            in_file: None,
            added: false,
            pair: None,
        }
    }

    /// The line of `file` it is, as `side` shows it: of the side's own file, or for one it
    /// removed, of the base.
    pub(crate) fn of(self, file: ConflictSide, side: ConflictSide) -> Option<usize> {
        match self {
            SideLine::Own { in_file, .. } if file == side => in_file,
            SideLine::Removed { line, .. } if file == ConflictSide::Base => Some(line),
            _ => None,
        }
    }

    /// How the line is marked, which it isn't once its side is `dismissed`.
    pub(crate) fn kind(self, dismissed: bool) -> LineKind {
        match self {
            _ if dismissed => LineKind::Context,
            SideLine::Own { added: false, .. } => LineKind::Context,
            SideLine::Own { .. } => LineKind::Added,
            SideLine::Removed { .. } => LineKind::Removed,
        }
    }

    /// The same line with the text's lines counted from `to` where they were from `from`.
    fn moved(self, from: usize, to: usize) -> Self {
        let moved = |line: usize| line - from + to;
        match self {
            SideLine::Own {
                line,
                in_file,
                added,
                pair,
            } => SideLine::Own {
                line: moved(line),
                in_file,
                added,
                pair,
            },
            SideLine::Removed { line, pair } => SideLine::Removed {
                line,
                pair: pair.map(moved),
            },
        }
    }
}

/// A conflict and what each of [`SIDES`] shows in it.
#[derive(Clone, Debug)]
pub(crate) struct SidedConflict {
    pub(crate) framed: Framed,
    /// As Git left the conflict, by the lines of the text with no conflict settled.
    pub(crate) sides: [Vec<SideLine>; 2],
    /// As the text has them now, by its lines. None for a dismissed side once the conflict is
    /// settled, which left the text, and for lines that were never in it.
    pub(crate) kept: [Option<Vec<SideLine>>; 2],
}

/// What both sides started from, and what each side's file changed in it.
pub(crate) struct Base {
    text: Rope,
    changes: [LineDiff; 2],
}

impl Base {
    pub(crate) fn new(text: Rope, files: [&str; 2]) -> Self {
        let whole = text.to_string();
        Self {
            text,
            changes: files.map(|file| LineDiff::new(&whole, file)),
        }
    }

    /// Marks a side's `lines` of `text` against the lines of the base that lines
    /// `in_file` of the side's file came from.
    fn mark(
        &self,
        side: usize,
        in_file: Range<usize>,
        text: &Rope,
        lines: Range<usize>,
    ) -> Vec<SideLine> {
        let changes = &self.changes[side];
        let old = came_from(changes, in_file);
        let read = |rope: &Rope, lines: Range<usize>| {
            let (start, end) = (rope.line_to_byte(lines.start), rope.line_to_byte(lines.end));
            rope.byte_slice(start..end).to_string()
        };
        let (mut before, after) = (read(&self.text, old.clone()), read(text, lines.clone()));
        // Git ends every line in a conflict with a line break, even when the base's last has none.
        if !before.is_empty() && !before.ends_with('\n') {
            before.push_str(if after.ends_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            });
        }
        let diff = LineDiff::new(&before, &after);
        let mut shown = Vec::with_capacity(lines.len());
        let mut next = 0;
        for ChangedLines { old: gone, new } in diff.changes {
            shown.extend((next..new.start).map(|nth| SideLine::plain(lines.start + nth)));
            shown.extend(
                gone.clone()
                    .enumerate()
                    .map(|(nth, line)| SideLine::Removed {
                        line: old.start + line,
                        pair: (nth < new.len()).then(|| lines.start + new.start + nth),
                    }),
            );
            shown.extend(new.clone().enumerate().map(|(nth, line)| SideLine::Own {
                line: lines.start + line,
                in_file: None,
                added: true,
                pair: (nth < gone.len()).then(|| old.start + gone.start + nth),
            }));
            next = new.end;
        }
        shown.extend((next..lines.len()).map(|nth| SideLine::plain(lines.start + nth)));
        shown
    }
}

/// The lines of `diff`'s old text that `lines` of the new one came from, with the ones removed at
/// either end. A change that starts or ends inside `lines` pairs up from its top.
fn came_from(diff: &LineDiff, lines: Range<usize>) -> Range<usize> {
    let old = |at: usize, passed: usize| {
        let Some(change) = passed.checked_sub(1).map(|last| &diff.changes[last]) else {
            return at;
        };
        if at < change.new.end {
            (change.old.start + at - change.new.start).min(change.old.end)
        } else {
            change.old.end + at - change.new.end
        }
    };
    let changes = &diff.changes;
    let above = changes.partition_point(|change| change.new.start < lines.start);
    let through = changes.partition_point(|change| change.new.start <= lines.end);
    old(lines.start, above)..old(lines.end, through)
}

/// Says which line of the side's file each of its own `lines` is, given their `numbers` there
/// from line `start` of the text on.
fn number(lines: &mut [SideLine], start: usize, numbers: &[Option<usize>]) {
    for shown in lines {
        if let SideLine::Own { line, in_file, .. } = shown {
            *in_file = numbers.get(*line - start).copied().flatten();
        }
    }
}

/// The conflicts that show with what each side has in them, and how each side's file lines up
/// with the text.
pub(crate) struct Sided {
    pub(crate) conflicts: Vec<SidedConflict>,
    /// None until the sides are read.
    pub(crate) files: Option<[SideFile; 2]>,
}

impl Sided {
    /// `unsettled` is the `text` with none of its `framed` conflicts settled, and `files` the two
    /// sides' whole files. Without a `base`, as when both sides added the file, no line is marked.
    pub(crate) fn new(
        text: &Rope,
        unsettled: &Rope,
        framed: &[Framed],
        files: Option<[&str; 2]>,
        base: Option<&Base>,
    ) -> Self {
        let files = files.map(|files| {
            [0, 1].map(|nth| {
                // Markers in a file that's settled are lines of its own.
                let taken = match framed.is_empty() {
                    true => text.to_string(),
                    false => taking(unsettled, SIDES[nth]),
                };
                SideFile(LineDiff::new(files[nth], &taken))
            })
        });
        // How many more lines the unsettled text has above a conflict than taking each side
        // leaves.
        let mut dropped = [0; 2];
        let conflicts = framed.iter().map(|framed| {
            let conflict = &framed.conflict;
            let start = conflict.lines().start;
            let [ours, theirs] = [0, 1].map(|nth| {
                let lines = conflict.side(SIDES[nth]);
                let above = dropped[nth] + lines.start - start;
                dropped[nth] += conflict.lines().len() - lines.len();
                let file = files.as_ref().map(|files| &files[nth]);
                let numbers: Vec<_> = (lines.clone())
                    .map(|line| file?.paired(line - above))
                    .collect();
                let in_file = file.map(|file| {
                    let taken = lines.start - above..lines.end - above;
                    came_from(&file.0, taken)
                });
                let marked = |text: &Rope, lines: Range<usize>| {
                    let from = lines.start;
                    let mut shown = match base.zip(in_file.clone()) {
                        Some((base, in_file)) => base.mark(nth, in_file, text, lines),
                        None => lines.map(SideLine::plain).collect(),
                    };
                    number(&mut shown, from, &numbers);
                    shown
                };
                let side = marked(unsettled, lines);
                let kept = match &framed.landed {
                    Some(landed) => landed[nth].clone().map(|lines| marked(text, lines)),
                    None if !framed.in_text => None,
                    None => {
                        let moved = |line: &SideLine| line.moved(start, framed.lines.start);
                        Some(side.iter().map(moved).collect())
                    }
                };
                (side, kept)
            });
            SidedConflict {
                framed: framed.clone(),
                sides: [ours.0, theirs.0],
                kept: [ours.1, theirs.1],
            }
        });
        Self {
            conflicts: conflicts.collect(),
            files,
        }
    }
}

/// How one side's file differs from the merged text as taking that side everywhere leaves it,
/// which is the side's file plus what merged in cleanly from the other.
pub(crate) struct SideFile(LineDiff);

impl SideFile {
    /// The side's line beside line `at` of the merged text taking this side, if it has one.
    pub(crate) fn paired(&self, at: usize) -> Option<usize> {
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
    pub(crate) fn alone_before(&self, at: usize) -> Range<usize> {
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
