//! A file one side of a merge deleted, as one conflict over all of it. Accepting either side
//! dismisses the other, and the text stays as it is: the answer only says whether to keep the file.

use components::Answer;
use model::{Conflict, ConflictSide, Rope, conflicts};

use super::Framed;

/// Git's own markers are at least this long.
const SHORTEST_MARKER: usize = 7;

pub(crate) struct WholeFile {
    deleted: ConflictSide,
    accepted: Option<ConflictSide>,
    conflict: Conflict,
    /// The side that kept the file and the one with nothing, between the markers of `conflict`.
    pub(super) unsettled: Rope,
}

impl WholeFile {
    /// The file that one side `deleted` and the other has as `kept`, with no answer.
    pub(super) fn new(deleted: ConflictSide, kept: &Rope) -> Self {
        // Longer than any line of the file, so none is taken for a marker.
        let longest = kept.lines().map(|line| line.len_bytes()).max();
        let len = longest.unwrap_or_default().max(SHORTEST_MARKER) + 1;
        let marker = |kind: &str| kind.repeat(len) + "\n";
        let mut kept = kept.to_string();
        if !kept.is_empty() && !kept.ends_with('\n') {
            kept.push('\n');
        }
        let (ours, theirs) = match deleted {
            ConflictSide::Ours => ("", kept.as_str()),
            _ => (kept.as_str(), ""),
        };
        let marked = [&marker("<"), ours, &marker("="), theirs, &marker(">")].concat();
        let unsettled = Rope::from(marked);
        let conflict = conflicts(&unsettled).pop().expect("it was just marked");
        Self {
            deleted,
            accepted: None,
            conflict,
            unsettled,
        }
    }

    pub(super) fn answer(&self, side: ConflictSide) -> Option<Answer> {
        let accepted = self.accepted? == side;
        Some(match accepted {
            true => Answer::Accepted,
            false => Answer::Dismissed,
        })
    }

    pub(super) fn accepted(&self) -> Option<ConflictSide> {
        self.accepted
    }

    pub(super) fn accept(&mut self, side: Option<ConflictSide>) {
        self.accepted = side;
    }

    /// Answers for a file that's settled already by whether it's `present`, unless it has an answer.
    pub(super) fn settled_with(&mut self, present: bool) {
        let kept = Self::taken(self.deleted, Answer::Dismissed);
        self.accepted
            .get_or_insert(if present { kept } else { self.deleted });
    }

    /// The side an answer accepts, when `side` is given `answer`.
    pub(super) fn taken(side: ConflictSide, answer: Answer) -> ConflictSide {
        match (side, answer) {
            (side, Answer::Accepted) => side,
            (ConflictSide::Ours, Answer::Dismissed) => ConflictSide::Theirs,
            (_, Answer::Dismissed) => ConflictSide::Ours,
        }
    }

    pub(crate) fn deleted(&self) -> ConflictSide {
        self.deleted
    }

    pub(super) fn is_kept(&self) -> bool {
        self.accepted.is_some_and(|side| side != self.deleted)
    }

    pub(super) fn is_deleted(&self) -> bool {
        self.accepted == Some(self.deleted)
    }

    /// The conflict as it shows over the `text`, whose lines are the result once the file is kept.
    pub(super) fn framed(&self, text: &Rope) -> Framed {
        let lines = 0..text.len_lines();
        let kept = || match text.line(lines.end - 1).len_bytes() {
            // The cursor's line after the last line break is under the conflict.
            0 => 0..lines.end - 1,
            _ => lines.clone(),
        };
        let (lines, landed) = match self.accepted {
            Some(ConflictSide::Ours) if self.is_kept() => (kept(), Some([Some(kept()), None])),
            Some(_) if self.is_kept() => (kept(), Some([None, Some(kept())])),
            Some(_) => (lines.clone(), Some([None, None])),
            None => (lines.clone(), None),
        };
        Framed {
            conflict: self.conflict.clone(),
            result: match self.is_kept() {
                true => lines.clone(),
                false => 0..0,
            },
            lines,
            in_text: false,
            landed,
            previewed: 0,
            blank: false,
            given: None,
        }
    }
}

#[cfg(test)]
mod tests;
