//! The answers one conflict got, and where it is in the text while edits move it, until the file
//! is marked resolved.

use std::ops::Range;

use components::Answer;
use model::{ConflictSide, Rope};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Given {
    /// The bytes the conflict covers, or once it's settled, the ones the accepted sides left.
    pub(super) bytes: Range<usize>,
    /// In the order they were given, one for each side at most.
    pub(super) answers: Vec<(ConflictSide, Answer)>,
    pub(super) settled: Option<Settled>,
}

/// What's kept of a conflict whose sides both have their answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    /// The conflict as Git left it, markers included.
    pub(super) original: String,
    /// The byte where the lines of the side answered second start.
    pub(super) second: usize,
}

impl Given {
    pub(super) fn answer(&self, side: ConflictSide) -> Option<Answer> {
        let mut answers = self.answers.iter();
        answers.find(|(of, _)| *of == side).map(|(_, it)| *it)
    }

    /// The bytes `side`'s lines are at, once the conflict is settled with the side accepted.
    pub(super) fn landed(&self, side: ConflictSide) -> Option<Range<usize>> {
        let second = self.settled.as_ref()?.second;
        let nth = self.answers.iter().position(|(of, _)| *of == side)?;
        let accepted = self.answers[nth].1 == Answer::Accepted;
        accepted.then_some(match nth {
            0 => self.bytes.start..second,
            _ => second..self.bytes.end,
        })
    }

    /// Follows an edit that put `new` where `old` was. `above` says the edit is one above it even
    /// where they touch. False when the edit undoes what was answered for: any change inside a
    /// conflict that waits, or one that reaches over a settled one's edge.
    pub(super) fn follow(&mut self, old: &Range<usize>, new: &Range<usize>, above: bool) -> bool {
        let moved = |offset: usize| offset - old.end + new.end;
        let Range { start, end } = self.bytes;
        let settled = self.settled.is_some();
        // Typing at the start of a settled conflict's first line changes that line.
        let at_start = settled && !above && old.is_empty() && old.start == start;
        if old.start >= end && !(above && old.end <= start) {
            return true;
        }
        if old.end <= start && !at_start {
            self.bytes = moved(start)..moved(end);
            if let Some(settled) = &mut self.settled {
                settled.second = moved(settled.second);
            }
            return true;
        }
        let Some(settled) = &mut self.settled else {
            return false;
        };
        let inside = start <= old.start && old.end <= end;
        if !inside || (old.start < settled.second && settled.second < old.end) {
            return false;
        }
        if old.start < settled.second {
            settled.second = moved(settled.second);
        }
        self.bytes.end = moved(end);
        true
    }

    /// Whether it still covers whole lines of `text`, which joining a line onto its first or last
    /// one ends, as does a line under a conflict that ended the file without a line break.
    pub(super) fn covers_lines(&self, text: &Rope) -> bool {
        let last = |byte| byte == text.len_bytes();
        let starts = |byte| last(byte) || text.line_to_byte(text.byte_to_line(byte)) == byte;
        let Range { start, end } = self.bytes;
        let settled = self.settled.as_ref();
        [start, end].into_iter().all(starts)
            && settled
                .is_none_or(|it| starts(it.second) && (last(end) || it.original.ends_with('\n')))
    }
}
