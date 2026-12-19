//! The conflicts Git left in a text, found by their marker lines.

use std::ops::Range;

use text::Rope;

/// How long Git makes a marker, unless a repository's `conflict-marker-size` says otherwise.
const MARKER_LEN: usize = 7;

/// One of the texts a conflict holds, by where Git writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConflictSide {
    /// Under `<<<<<<<`: the branch that was checked out.
    Ours,
    /// Under `|||||||`: what both sides started from, which only the diff3 style writes. It's
    /// there to read, never to take.
    Base,
    /// Under `=======`: the branch coming in.
    Theirs,
}

impl ConflictSide {
    /// In the order Git writes them.
    const ALL: [ConflictSide; 3] = [ConflictSide::Ours, ConflictSide::Base, ConflictSide::Theirs];
}

/// A conflict, by the lines its markers are on. Each side's lines run from under its marker to
/// the next marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    start: usize,
    base: Option<usize>,
    middle: usize,
    end: usize,
    ours_label: String,
    base_label: String,
    theirs_label: String,
}

impl Conflict {
    /// Every line of it, markers included.
    pub fn lines(&self) -> Range<usize> {
        self.start..self.end + 1
    }

    /// The line `side`'s marker is on. Only a diff3 conflict has one for the base.
    pub fn marker(&self, side: ConflictSide) -> Option<usize> {
        match side {
            ConflictSide::Ours => Some(self.start),
            ConflictSide::Base => self.base,
            ConflictSide::Theirs => Some(self.middle),
        }
    }

    /// The `>>>>>>>` line that closes it.
    pub fn end(&self) -> usize {
        self.end
    }

    /// The lines of `side`, which may be none.
    pub fn side(&self, side: ConflictSide) -> Range<usize> {
        match side {
            ConflictSide::Ours => self.start + 1..self.base.unwrap_or(self.middle),
            ConflictSide::Base => self.base.map_or(0..0, |base| base + 1..self.middle),
            ConflictSide::Theirs => self.middle + 1..self.end,
        }
    }

    /// What Git calls `side` on its marker, such as `HEAD` or a branch's name. Empty when the
    /// marker names nothing.
    pub fn label(&self, side: ConflictSide) -> &str {
        match side {
            ConflictSide::Ours => &self.ours_label,
            ConflictSide::Base => &self.base_label,
            ConflictSide::Theirs => &self.theirs_label,
        }
    }

    /// Which side `line` belongs to, if it's one of a side's lines and not a marker.
    pub fn side_of(&self, line: usize) -> Option<ConflictSide> {
        ConflictSide::ALL
            .into_iter()
            .find(|side| self.side(*side).contains(&line))
    }

    /// Which side's marker is on `line`, if one is.
    pub fn marker_of(&self, line: usize) -> Option<ConflictSide> {
        ConflictSide::ALL
            .into_iter()
            .find(|side| self.marker(*side) == Some(line))
    }
}

/// The conflicts in `text`, from the top. Markers that don't make a whole conflict are left as
/// the text they are.
pub fn conflicts(text: &Rope) -> Vec<Conflict> {
    /// A conflict whose closing marker hasn't come yet.
    struct Open {
        start: usize,
        ours_label: String,
        base: Option<(usize, String)>,
        middle: Option<usize>,
    }

    let mut found = Vec::new();
    let mut open: Option<Open> = None;
    for (index, line) in text.lines().enumerate() {
        let Some(kind) = marker(line.bytes()) else {
            continue;
        };
        let label = line.byte_slice(MARKER_LEN..).to_string().trim().to_owned();
        match (kind, &mut open) {
            (b'<', _) => {
                open = Some(Open {
                    start: index,
                    ours_label: label,
                    base: None,
                    middle: None,
                });
            }
            (b'|', Some(open)) if open.base.is_none() && open.middle.is_none() => {
                open.base = Some((index, label));
            }
            (b'=', Some(open)) if open.middle.is_none() => open.middle = Some(index),
            (
                b'>',
                Some(Open {
                    middle: Some(middle),
                    ..
                }),
            ) => {
                let middle = *middle;
                let Open {
                    start,
                    ours_label,
                    base,
                    ..
                } = open.take().expect("matched as open");
                let (base, base_label) = base.unzip();
                found.push(Conflict {
                    start,
                    base,
                    middle,
                    end: index,
                    ours_label,
                    base_label: base_label.unwrap_or_default(),
                    theirs_label: label,
                });
            }
            _ => {}
        }
    }
    found
}

/// `text` with each conflict replaced by its `side`'s lines, as taking that side everywhere
/// leaves it.
pub fn taking(text: &Rope, side: ConflictSide) -> String {
    let lines = |lines: Range<usize>| {
        text.byte_slice(text.line_to_byte(lines.start)..text.line_to_byte(lines.end))
    };
    let mut taken = String::with_capacity(text.len_bytes());
    let mut next = 0;
    for conflict in conflicts(text) {
        taken.extend(lines(next..conflict.lines().start).chunks());
        taken.extend(lines(conflict.side(side)).chunks());
        next = conflict.lines().end;
    }
    taken.extend(lines(next..text.len_lines()).chunks());
    taken
}

/// The character a marker line repeats, if `line` is one's bytes: the character seven times, then
/// the line's end or a space before a name.
fn marker(mut line: impl Iterator<Item = u8>) -> Option<u8> {
    let kind = line.next().filter(|byte| b"<|=>".contains(byte))?;
    let repeats = line.by_ref().take(MARKER_LEN - 1);
    let whole = repeats.filter(|byte| *byte == kind).count() == MARKER_LEN - 1;
    let ends = line.next().is_none_or(|byte| byte.is_ascii_whitespace());
    (whole && ends).then_some(kind)
}

#[cfg(test)]
mod tests;
