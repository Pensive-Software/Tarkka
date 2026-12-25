//! One time Git stopped on conflicts: a merge stops once, and a rebase at each commit that has any.
//! Nothing here is kept for the next one.

use std::{cmp::Ordering, path::Path};

use gpui::{App, Task};
use model::Replayed;

use super::{
    binary_file::BinaryFile, file::ConflictFile, finishing::Ending, picture, settling::Given,
};
use crate::editor::ConflictStep;

pub(super) struct Round {
    /// The commit the rebase stopped on. `None` in a merge.
    pub commit: Option<Replayed>,
    /// Every file it stopped on, settled or not, in Git's order.
    pub files: Vec<ConflictFile>,
    pub shown: usize,
    /// Which way the last step to another file went, and how many there have been.
    pub turned: Option<(ConflictStep, usize)>,
    /// Whether the shown file goes to the first conflict it has left once it's read.
    pub arriving: bool,
    /// Reads the files one after another, the shown one first.
    pub reading: Option<Task<()>>,
    /// What Cmd Z takes back, the latest last.
    pub given: Vec<Given>,
    pub ending: Ending,
}

impl Round {
    pub fn new(commit: Option<Replayed>) -> Self {
        Self {
            commit,
            files: Vec::new(),
            shown: 0,
            turned: None,
            arriving: true,
            reading: None,
            given: Vec::new(),
            ending: Ending::default(),
        }
    }

    pub fn shown_file(&self) -> Option<&ConflictFile> {
        self.files.get(self.shown)
    }

    pub fn position(&self, path: &Path) -> Option<usize> {
        self.files.iter().position(|file| file.path == path)
    }

    pub fn file(&self, path: &Path) -> Option<&ConflictFile> {
        self.files.iter().find(|file| file.path == path)
    }

    pub fn file_mut(&mut self, path: &Path) -> Option<&mut ConflictFile> {
        self.files.iter_mut().find(|file| file.path == path)
    }

    pub fn binary_mut(&mut self, path: &Path) -> Option<&mut BinaryFile> {
        self.file_mut(path)?.binary.as_mut()
    }

    /// The shown file when it hasn't been read, or else the first that hasn't.
    pub fn next_unread(&mut self) -> Option<&mut ConflictFile> {
        let unread = |file: &ConflictFile| file.opened.is_none();
        let at = match self.shown_file().is_some_and(unread) {
            true => self.shown,
            false => self.files.iter().position(unread)?,
        };
        self.files.get_mut(at)
    }

    pub fn turn_to(&mut self, file: usize) {
        let turns = self.turned.map_or(0, |(_, turns)| turns);
        let way = match file.cmp(&self.shown) {
            Ordering::Equal => return,
            Ordering::Greater => ConflictStep::Next,
            Ordering::Less => ConflictStep::Previous,
        };
        self.turned = Some((way, turns + 1));
        self.shown = file;
    }
}

/// Lets go of the files' pictures, which GPUI keeps until it's told to.
pub(super) fn drop_pictures(files: &[ConflictFile], cx: &mut App) {
    let binaries = files.iter().filter_map(|file| file.binary.as_ref());
    binaries
        .flat_map(BinaryFile::images)
        .for_each(|image| picture::let_go(image, cx));
}
