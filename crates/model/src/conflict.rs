//! The conflicts Git left in a text, found by their marker lines.

use std::ops::Range;

use text::Rope;

/// The shortest Git makes a marker, unless a repository's `conflict-marker-size` says otherwise.
/// It makes longer ones where each side renamed the file differently, and for a conflict inside
/// another one's base.
const SHORTEST: usize = 7;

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

/// The conflicts in `text`, from the top. Each one's markers are as long as each other, and ones of
/// another length inside it belong to its sides. Markers that don't make a whole conflict are left
/// as the text they are, for [`stray_markers`].
pub fn conflicts(text: &Rope) -> Vec<Conflict> {
    /// A conflict whose closing marker hasn't come yet.
    struct Open {
        len: usize,
        start: usize,
        ours_label: String,
        base: Option<(usize, String)>,
        middle: Option<usize>,
    }

    let mut found: Vec<Conflict> = Vec::new();
    // From the top, one of each length at most.
    let mut opened: Vec<Open> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let Some(Marker { kind, len }) = marker(line.bytes()) else {
            continue;
        };
        let label = || line.byte_slice(len..).to_string().trim().to_owned();
        if kind == b'<' {
            opened.retain(|open| open.len != len);
            opened.push(Open {
                len,
                start: index,
                ours_label: label(),
                base: None,
                middle: None,
            });
            continue;
        }
        let Some(nth) = opened.iter().position(|open| open.len == len) else {
            continue;
        };
        let open = &mut opened[nth];
        match (kind, open.middle) {
            (b'|', None) if open.base.is_none() => open.base = Some((index, label())),
            (b'=', None) => open.middle = Some(index),
            (b'>', Some(middle)) => {
                let open = opened.drain(nth..).next().expect("found as opened");
                let (base, base_label) = open.base.unzip();
                while found.pop_if(|inside| inside.start > open.start).is_some() {}
                found.push(Conflict {
                    start: open.start,
                    base,
                    middle,
                    end: index,
                    ours_label: open.ours_label,
                    base_label: base_label.unwrap_or_default(),
                    theirs_label: label(),
                });
            }
            _ => {}
        }
    }
    found
}

/// The lines of `text` with a marker that's in no whole conflict, such as one left behind by
/// settling a conflict by hand. A `=======` is only one after another that starts a side or before
/// one that ends a conflict, since Markdown underlines headings with it.
pub fn stray_markers(text: &Rope) -> Vec<usize> {
    let mut conflicts = conflicts(text).into_iter().peekable();
    let marked = text
        .lines()
        .enumerate()
        .filter_map(|(index, line)| Some((index, marker(line.bytes())?.kind)));
    let outside: Vec<_> = marked
        .filter(|(line, _)| {
            while conflicts.next_if(|it| it.end < *line).is_some() {}
            conflicts.peek().is_none_or(|it| *line < it.start)
        })
        .collect();
    let kind = |nth: Option<usize>| outside.get(nth?).map(|(_, kind)| *kind);
    let strays = outside.iter().enumerate().filter(|(nth, (_, own))| {
        *own != b'='
            || matches!(kind(nth.checked_sub(1)), Some(b'<' | b'|'))
            || kind(Some(nth + 1)) == Some(b'>')
    });
    strays.map(|(_, (line, _))| *line).collect()
}

/// Whether `text` has a conflict or a marker left behind by one.
pub(crate) fn has_markers(text: &Rope) -> bool {
    !conflicts(text).is_empty() || !stray_markers(text).is_empty()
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

struct Marker {
    /// The character it repeats.
    kind: u8,
    len: usize,
}

/// The marker on a line of these bytes, if it's one: a character repeated from its start, then the
/// line's end or a space before a name.
fn marker(mut line: impl Iterator<Item = u8>) -> Option<Marker> {
    let kind = line.next().filter(|byte| b"<|=>".contains(byte))?;
    let mut len = 1;
    let after = line.find(|byte| {
        let repeats = *byte == kind;
        len += usize::from(repeats);
        !repeats
    });
    let ends = after.is_none_or(|byte| byte.is_ascii_whitespace());
    (len >= SHORTEST && ends).then_some(Marker { kind, len })
}

#[cfg(test)]
mod tests;
