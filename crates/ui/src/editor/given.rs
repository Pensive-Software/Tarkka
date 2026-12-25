//! The answers one conflict got, and where it is in the text while edits move it, for as long as
//! they can be taken back.

use std::ops::Range;

use components::Answer;
use model::{ConflictSide, Rope};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Given {
    pub(super) now: Answered,
    /// The byte where the user's own text over the conflict starts, or where the conflict does
    /// without any.
    pub(super) own: usize,
    /// What each answer that changed the text took it from, for an undo to go back to.
    before: Vec<Answered>,
    /// What each undo took it back from, for a redo.
    after: Vec<Answered>,
}

/// A conflict as its answers have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Answered {
    /// The bytes the conflict covers, or once it's settled, the ones the accepted sides left.
    pub(super) bytes: Range<usize>,
    /// In the order they were given, one for each side at most.
    pub(super) answers: Vec<(ConflictSide, Answer)>,
    /// The side dismissed only because the other was accepted.
    implied: Option<ConflictSide>,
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

/// The side across from `side`.
pub(crate) fn other(side: ConflictSide) -> ConflictSide {
    match side {
        ConflictSide::Ours => ConflictSide::Theirs,
        _ => ConflictSide::Ours,
    }
}

impl Given {
    /// A conflict that covers `bytes`, with no answers.
    pub(super) fn new(bytes: Range<usize>) -> Self {
        Self {
            own: bytes.start,
            now: Answered {
                bytes,
                answers: Vec::new(),
                implied: None,
                settled: None,
            },
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    /// Gives `side` its `answer`, or takes back the one it has. With `one`, accepting it dismisses a
    /// side that waits, and taking back one of two accepted sides leaves the other accepted alone.
    pub(super) fn give(&mut self, side: ConflictSide, answer: Option<Answer>, one: bool) {
        let [was, others] = [side, other(side)].map(|side| self.answer(side));
        let (accepted, dismissed) = (Some(Answer::Accepted), Some(Answer::Dismissed));
        let implied = self.now.implied.take();
        self.now.answers.retain(|(of, _)| *of != side);
        let mut add = |side, answer: Option<Answer>| {
            self.now.answers.extend(answer.map(|answer| (side, answer)));
        };
        if one && answer == accepted && others.is_none() {
            add(side, accepted);
            add(other(side), dismissed);
            self.now.implied = Some(other(side));
        } else if one && answer.is_none() && was == accepted && others == accepted {
            add(side, dismissed);
            self.now.implied = Some(side);
        } else if answer.is_none() && implied == Some(other(side)) {
            self.now.answers.clear();
        } else {
            add(side, answer);
            self.now.implied = implied.filter(|of| *of != side);
        }
    }

    /// Follows the edit its last answer made to the text, which now has it over `bytes`, from how
    /// it `was`.
    pub(super) fn changed(&mut self, was: Answered, bytes: Range<usize>) {
        self.now.bytes = bytes;
        self.before.push(was);
        self.after.clear();
    }

    pub(super) fn answer(&self, side: ConflictSide) -> Option<Answer> {
        let mut answers = self.now.answers.iter();
        answers.find(|(of, _)| *of == side).map(|(_, it)| *it)
    }

    /// The sides that were accepted, in the order they were.
    pub(super) fn accepted(&self) -> impl Iterator<Item = ConflictSide> {
        let accepted = |(side, answer): &(_, _)| (*answer == Answer::Accepted).then_some(*side);
        self.now.answers.iter().filter_map(accepted)
    }

    /// The first line of `text` that's all the user's own, or the conflict's without any. An edit
    /// that joins the start of theirs onto a line above leaves that one out.
    pub(super) fn first_line(&self, text: &Rope) -> usize {
        let line = text.byte_to_line(self.own);
        let joined = text.line_to_byte(line) < self.own;
        (line + usize::from(joined)).min(text.byte_to_line(self.now.bytes.start))
    }

    /// The bytes `side`'s lines are at, once the conflict is settled with the side accepted.
    pub(super) fn landed(&self, side: ConflictSide) -> Option<Range<usize>> {
        let second = self.now.settled.as_ref()?.second;
        let nth = self.now.answers.iter().position(|(of, _)| *of == side)?;
        let accepted = self.now.answers[nth].1 == Answer::Accepted;
        accepted.then_some(match nth {
            0 => self.now.bytes.start..second,
            _ => second..self.now.bytes.end,
        })
    }

    /// Follows an edit that put `new` where `old` was. `above` says the edit is one above it even
    /// where they touch, which otherwise is the user's own text over a conflict that waits. False
    /// when the edit undoes what was answered for: any change inside a conflict that waits, or one
    /// that reaches over a settled one's edge.
    pub(super) fn follow(&mut self, old: &Range<usize>, new: &Range<usize>, above: bool) -> bool {
        let moved = |offset: usize| offset - old.end + new.end;
        let Range { start, end } = self.now.bytes;
        let settled = self.now.settled.is_some();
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
            self.now.bytes = moved(start)..moved(end);
            if let Some(settled) = &mut self.now.settled {
                settled.second = moved(settled.second);
            }
            return true;
        }
        let Some(settled) = &mut self.now.settled else {
            return false;
        };
        let inside = start <= old.start && old.end <= end;
        if !inside || (old.start < settled.second && settled.second < old.end) {
            return false;
        }
        if old.start < settled.second {
            settled.second = moved(settled.second);
        }
        self.now.bytes.end = moved(end);
        true
    }

    /// Follows an edit that undoes the last answer that changed the text, or does it again after
    /// that, as a redo does. False for any other.
    pub(super) fn undo_or_redo(&mut self, old: &Range<usize>, new: &Range<usize>) -> bool {
        if *old != self.now.bytes {
            return false;
        }
        let was = |it: &mut Answered| it.bytes == *new;
        if let Some(before) = self.before.pop_if(was) {
            self.after.push(std::mem::replace(&mut self.now, before));
        } else if let Some(after) = self.after.pop_if(was) {
            self.before.push(std::mem::replace(&mut self.now, after));
        } else {
            return false;
        }
        true
    }

    /// Whether it still covers whole lines of `text`, which joining a line onto its first or last
    /// one ends, as does a line under a conflict that ended the file without a line break.
    pub(super) fn covers_lines(&self, text: &Rope) -> bool {
        let last = |byte| byte == text.len_bytes();
        let starts = |byte| last(byte) || text.line_to_byte(text.byte_to_line(byte)) == byte;
        let Range { start, end } = self.now.bytes;
        let settled = self.now.settled.as_ref();
        [start, end].into_iter().all(starts)
            && settled
                .is_none_or(|it| starts(it.second) && (last(end) || it.original.ends_with('\n')))
    }
}
