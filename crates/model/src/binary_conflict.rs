//! A conflicted file with no lines to take from each side, such as a picture: what both sides
//! have, and what's on disk.

use crate::{ConflictSide, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryConflict {
    /// Missing on the side that deleted the file.
    pub ours: Version,
    pub theirs: Version,
    pub on_disk: Version,
}

impl BinaryConflict {
    pub fn side(&self, side: ConflictSide) -> &Version {
        match side {
            ConflictSide::Theirs => &self.theirs,
            _ => &self.ours,
        }
    }

    /// What the merge left on disk: ours, or theirs when ours deleted the file.
    pub fn as_merged(&self) -> &Version {
        match &self.ours {
            Version::Missing => &self.theirs,
            ours => ours,
        }
    }

    /// The side that has the file as it is on disk. None for one that's neither's.
    pub fn taken(&self) -> Option<ConflictSide> {
        let sides = [ConflictSide::Ours, ConflictSide::Theirs];
        (sides.into_iter()).find(|side| *self.side(*side) == self.on_disk)
    }
}
