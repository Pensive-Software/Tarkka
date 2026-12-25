//! The answers one conflict got, and where it is in the text while edits move it, for as long as
//! they can be taken back.

use std::ops::Range;

use components::Answer;
use model::{ConflictSide, Rope};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Given {
    /// The bytes the conflict covers, or once it's settled, the ones the accepted sides left.
    pub(super) bytes: Range<usize>,
    /// The byte where the user's own text over those starts, or where they do without any.
    pub(super) own: usize,
    /// In the order they were given, one for each side at most.
    pub(super) answers: Vec<(ConflictSide, Answer)>,
    pub(super) settled: Option<Settled>,
    /// What an undo took it back from, for a redo.
    undone: Option<Undone>,
}

/// A settled conflict whose settling was undone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Undone {
    answers: Vec<(ConflictSide, Answer)>,
    settled: Settled,
    /// The bytes it covered.
    bytes: Range<usize>,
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
    /// A conflict that covers `bytes`, with no answers.
    pub(super) fn new(bytes: Range<usize>) -> Self {
        Self {
            own: bytes.start,
            bytes,
            answers: Vec::new(),
            settled: None,
            undone: None,
        }
    }

    /// The conflict once an answer has it cover `bytes`.
    pub(super) fn covering(self, bytes: Range<usize>) -> Self {
        Self {
            bytes,
            undone: None,
            ..self
        }
    }

    pub(super) fn answer(&self, side: ConflictSide) -> Option<Answer> {
        let mut answers = self.answers.iter();
        answers.find(|(of, _)| *of == side).map(|(_, it)| *it)
    }

    /// The sides that were accepted, in the order they were.
    pub(super) fn accepted(&self) -> impl Iterator<Item = ConflictSide> {
        let accepted = |(side, answer): &(_, _)| (*answer == Answer::Accepted).then_some(*side);
        self.answers.iter().filter_map(accepted)
    }

    /// The first line of `text` that's all the user's own, or the conflict's without any. An edit
    /// that joins the start of theirs onto a line above leaves that one out.
    pub(super) fn first_line(&self, text: &Rope) -> usize {
        let line = text.byte_to_line(self.own);
        let joined = text.line_to_byte(line) < self.own;
        (line + usize::from(joined)).min(text.byte_to_line(self.bytes.start))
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
    /// where they touch, which otherwise is the user's own text over a conflict that waits. False
    /// when the edit undoes what was answered for: any change inside a conflict that waits, or one
    /// that reaches over a settled one's edge.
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
            let inside = self.own <= old.start && !above;
            self.own = match () {
                () if inside => self.own,
                () if old.end <= self.own => moved(self.own),
                () => new.end,
            };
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

    /// Follows an edit that puts the conflict back as Git left it, as an undo does, which takes back
    /// the answer that settled it. Or one that settles it again after that, as a redo does. False
    /// for any other.
    pub(super) fn undo_or_redo(&mut self, old: &Range<usize>, new: &Range<usize>) -> bool {
        if *old != self.bytes {
            return false;
        }
        let undoes = |settled: &mut Settled| settled.original.len() == new.len();
        if let Some(settled) = self.settled.take_if(undoes) {
            let answers = self.answers.clone();
            self.answers.truncate(1);
            self.undone = Some(Undone {
                answers,
                settled,
                bytes: old.clone(),
            });
        } else if let Some(undone) = self.undone.take_if(|undone| undone.bytes == *new) {
            self.answers = undone.answers;
            self.settled = Some(undone.settled);
        } else {
            return false;
        }
        self.bytes = new.clone();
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
