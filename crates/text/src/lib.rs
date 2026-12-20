//! Shared text values, with no I/O, GPUI or mutable document owner.
//!
//! Source ranges are half-open UTF-8 byte ranges. Offsets must be scalar boundaries;
//! neither conversion nor slicing silently rounds or normalizes text. CRLF is retained.

use std::{fmt, ops::Range, sync::Arc};

pub use ropey::Rope;

/// Opaque identity for one source during its owner's lifetime. Cloning retains identity;
/// constructing a new identity distinguishes reopened files and the two sides of a diff.
#[derive(Clone, Default)]
pub struct SourceId(Arc<()>);

impl PartialEq for SourceId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SourceId {}

impl fmt::Debug for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SourceId")
            .field(&Arc::as_ptr(&self.0))
            .finish()
    }
}

/// Revisions only have meaning together with source identity. They increase monotonically,
/// including undo/redo, and are never reused for a source. These stamps are process-local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStamp {
    pub source: SourceId,
    pub revision: usize,
}

impl SourceStamp {
    /// The next revision of the same source. Exhaustion is an error, never wraparound.
    pub fn next(&self) -> Self {
        Self {
            source: self.source.clone(),
            revision: self
                .revision
                .checked_add(1)
                .expect("source revision exhausted"),
        }
    }
}

/// A cheap Rope clone with a stable source stamp. The owner must issue a new revision
/// whenever its contents change. Mutating the owner's rope cannot change this value.
#[derive(Clone, Debug)]
pub struct TextSnapshot {
    stamp: SourceStamp,
    rope: Rope,
}

impl TextSnapshot {
    pub fn new(stamp: SourceStamp, rope: &Rope) -> Self {
        Self {
            stamp,
            rope: rope.clone(),
        }
    }

    pub fn stamp(&self) -> &SourceStamp {
        &self.stamp
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }
}

/// A zero-based LF line and UTF-8 byte column, suitable for incremental parser edits.
/// CR is an ordinary byte; the position between CR and LF is valid and preserves both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BytePoint {
    pub line: usize,
    pub column: usize,
}

/// An invalid or reversed range, an out-of-bounds offset, or an offset inside a scalar
/// (UTF-8) or surrogate pair (UTF-16). Strict boundaries return this instead of rounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidOffset;

impl fmt::Display for InvalidOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("offset is out of bounds or not on a character boundary")
    }
}

impl std::error::Error for InvalidOffset {}

/// Validates a half-open byte range, including order and both scalar boundaries.
pub fn validate_range(rope: &Rope, range: &Range<usize>) -> Result<(), InvalidOffset> {
    if range.start > range.end {
        return Err(InvalidOffset);
    }
    byte_to_char(rope, range.start)?;
    byte_to_char(rope, range.end)?;
    Ok(())
}

/// The scalar index at a UTF-8 boundary. Scalar indices are only used at the Rope boundary.
pub fn byte_to_char(rope: &Rope, byte: usize) -> Result<usize, InvalidOffset> {
    let char = rope.try_byte_to_char(byte).map_err(|_| InvalidOffset)?;
    (rope.char_to_byte(char) == byte)
        .then_some(char)
        .ok_or(InvalidOffset)
}

pub fn byte_to_utf16(rope: &Rope, byte: usize) -> Result<usize, InvalidOffset> {
    Ok(rope.char_to_utf16_cu(byte_to_char(rope, byte)?))
}

/// Rejects surrogate interiors and offsets beyond EOF. Platform input adapters may apply
/// their own documented clamping before entering this strict shared contract.
pub fn utf16_to_byte(rope: &Rope, utf16: usize) -> Result<usize, InvalidOffset> {
    let char = rope
        .try_utf16_cu_to_char(utf16)
        .map_err(|_| InvalidOffset)?;
    if rope.char_to_utf16_cu(char) != utf16 {
        return Err(InvalidOffset);
    }
    Ok(rope.char_to_byte(char))
}

pub fn byte_to_point(rope: &Rope, byte: usize) -> Result<BytePoint, InvalidOffset> {
    byte_to_char(rope, byte)?;
    let line = rope.byte_to_line(byte);
    Ok(BytePoint {
        line,
        column: byte - rope.line_to_byte(line),
    })
}

/// One replacement in a transaction. `old`/`old_points` refer to the text immediately
/// before this edit; `new`/`new_points` refer to the text immediately after it. Later edits
/// use that resulting text, not the original transaction's coordinate space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub old_points: Range<BytePoint>,
    pub new_points: Range<BytePoint>,
}

impl TextEdit {
    /// Describes a replacement without mutating or copying the source text.
    pub fn replacement(
        rope: &Rope,
        old: Range<usize>,
        inserted: &str,
    ) -> Result<Self, InvalidOffset> {
        validate_range(rope, &old)?;
        let start = byte_to_point(rope, old.start)?;
        let old_end = byte_to_point(rope, old.end)?;
        let lines = inserted.bytes().filter(|&byte| byte == b'\n').count();
        let new_end = BytePoint {
            line: start.line + lines,
            column: inserted
                .rfind('\n')
                .map_or(start.column + inserted.len(), |lf| inserted.len() - lf - 1),
        };
        Ok(Self {
            new: old.start..old.start + inserted.len(),
            old,
            old_points: start..old_end,
            new_points: start..new_end,
        })
    }
}

/// Which way an offset moves when an edit replaces the text around it or inserts at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bias {
    /// To the start of the new text, as the start of a range does.
    Before,
    /// To the end of the new text, as the end of a range does.
    After,
}

impl TextEdit {
    /// Where `offset`, in the text before this edit, is in the text after it. An offset
    /// inside the replaced bytes, or at either end of them, moves to the end `bias` names.
    pub fn map(&self, offset: usize, bias: Bias) -> usize {
        if offset < self.old.start {
            offset
        } else if offset > self.old.end {
            offset - self.old.end + self.new.end
        } else {
            match bias {
                Bias::Before => self.new.start,
                Bias::After => self.new.end,
            }
        }
    }

    /// A range in the text before this edit, in the text after it. It grows to cover
    /// whatever replaced bytes it overlapped or touched.
    pub fn map_range(&self, range: &Range<usize>) -> Range<usize> {
        self.map(range.start, Bias::Before)..self.map(range.end, Bias::After)
    }
}

/// One atomic publication: one revision for typing/replacement, an entire undo/redo group,
/// or a disk reload. `edits` are nonempty and in application order (undo reverses history;
/// redo follows it). No intermediate revision is published. A consumer that missed `before`
/// must rebuild from a snapshot rather than applying this transaction to unrelated text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub before: SourceStamp,
    pub after: SourceStamp,
    pub edits: Vec<TextEdit>,
}

impl TextChange {
    /// Earliest LF line invalidated by this ordered transaction.
    pub fn first_changed_line(&self) -> usize {
        self.edits
            .iter()
            .map(|edit| edit.old_points.start.line)
            .min()
            .expect("a change has edits")
    }

    /// `offset`, in the text at `before`, in the text at `after`. `None` when an edit
    /// replaced the bytes on both sides of it, so it no longer has a place.
    pub fn map_point(&self, offset: usize, bias: Bias) -> Option<usize> {
        self.edits.iter().try_fold(offset, |offset, edit| {
            (offset <= edit.old.start || offset >= edit.old.end).then(|| edit.map(offset, bias))
        })
    }

    /// `offset`, in the text at `before`, in the text at `after`. An offset an edit replaced
    /// or inserted at moves to the end `bias` names.
    pub fn map(&self, offset: usize, bias: Bias) -> usize {
        self.edits
            .iter()
            .fold(offset, |offset, edit| edit.map(offset, bias))
    }

    /// A range in the text at `before`, in the text at `after`, grown over any edit it touched.
    pub fn map_range(&self, range: &Range<usize>) -> Range<usize> {
        self.map(range.start, Bias::Before)..self.map(range.end, Bias::After)
    }
}

#[cfg(test)]
mod tests;
