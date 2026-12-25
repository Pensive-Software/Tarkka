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
    pub(super) answers: Answers,
    /// The side dismissed only because the other was accepted.
    implied: Option<ConflictSide>,
    pub(super) settled: Option<Settled>,
}

/// In the order they were given, one for each side at most.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answers(pub(super) Vec<(ConflictSide, Answer)>);

impl Answers {
    pub(crate) fn of(&self, side: ConflictSide) -> Option<Answer> {
        let mut answers = self.0.iter();
        answers.find(|(of, _)| *of == side).map(|(_, it)| *it)
    }

    /// In the order they were accepted.
    pub(crate) fn accepted(&self) -> impl Iterator<Item = ConflictSide> {
        let accepted = |(side, answer): &(_, _)| (*answer == Answer::Accepted).then_some(*side);
        self.0.iter().filter_map(accepted)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    /// The conflict as Git left it, markers included.
    pub(super) original: String,
    /// The byte where the lines of the side answered second start.
    pub(super) second: usize,
}

pub(crate) fn other(side: ConflictSide) -> ConflictSide {
    match side {
        ConflictSide::Ours => ConflictSide::Theirs,
        _ => ConflictSide::Ours,
    }
}

/// The side that ends up accepted by giving `side` its `answer`, where only one can stay.
pub(crate) fn accepted_side(side: ConflictSide, answer: Answer) -> ConflictSide {
    match answer {
        Answer::Accepted => side,
        Answer::Dismissed => other(side),
    }
}

impl Given {
    pub(super) fn new(bytes: Range<usize>) -> Self {
        Self {
            own: bytes.start,
            now: Answered {
                bytes,
                answers: Answers::default(),
                implied: None,
                settled: None,
            },
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    /// `None` takes the answer back. With `one`, accepting a side dismisses the other if it waits,
    /// and taking back one of two accepted sides leaves the other accepted alone.
    pub(super) fn give(&mut self, side: ConflictSide, answer: Option<Answer>, one: bool) {
        let [was, others] = [side, other(side)].map(|side| self.now.answers.of(side));
        let (accepted, dismissed) = (Some(Answer::Accepted), Some(Answer::Dismissed));
        let implied = self.now.implied.take();
        let answers = &mut self.now.answers.0;
        answers.retain(|(of, _)| *of != side);
        let mut add = |side, answer: Option<Answer>| {
            answers.extend(answer.map(|answer| (side, answer)));
        };
        if one && answer == accepted && others.is_none() {
            add(side, accepted);
            add(other(side), dismissed);
            self.now.implied = Some(other(side));
        } else if one && answer.is_none() && was == accepted && others == accepted {
            add(side, dismissed);
            self.now.implied = Some(side);
        } else if answer.is_none() && implied == Some(other(side)) {
            answers.clear();
        } else {
            add(side, answer);
            self.now.implied = implied.filter(|of| *of != side);
        }
    }

    /// Call it after an answer changed the text, with how the conflict `was`.
    pub(super) fn changed(&mut self, was: Answered, bytes: Range<usize>) {
        self.now.bytes = bytes;
        self.before.push(was);
        self.after.clear();
    }

    /// The conflict's first line when nothing of the user's own is over it. An edit that joins the
    /// start of theirs onto a line above leaves that line out.
    pub(super) fn first_line(&self, text: &Rope) -> usize {
        let line = text.byte_to_line(self.own);
        let joined = text.line_to_byte(line) < self.own;
        (line + usize::from(joined)).min(text.byte_to_line(self.now.bytes.start))
    }

    /// `None` unless the conflict is settled with `side` accepted.
    pub(super) fn landed(&self, side: ConflictSide) -> Option<Range<usize>> {
        let second = self.now.settled.as_ref()?.second;
        let answers = &self.now.answers.0;
        let nth = answers.iter().position(|(of, _)| *of == side)?;
        let accepted = answers[nth].1 == Answer::Accepted;
        accepted.then_some(match nth {
            0 => self.now.bytes.start..second,
            _ => second..self.now.bytes.end,
        })
    }

    /// `above` puts an edit that touches the conflict's start above it. Otherwise that edit is the
    /// user's own text over a conflict that waits. False when the edit undoes what was answered
    /// for, by changing the inside of a conflict that waits or reaching over a settled one's edge.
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

    /// True when the edit undoes the last answer that changed the text, or redoes it.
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

    /// Joining a line onto its first or last one ends that, and so does a line under a conflict
    /// that ended the file without a line break.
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
