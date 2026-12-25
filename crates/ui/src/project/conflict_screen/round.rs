//! One time Git stopped on conflicts: a merge stops once, a rebase at each commit that has any, and
//! a stash each time one is brought back. Nothing here is kept for the next one.

use std::{cmp::Ordering, path::Path};

use gpui::{App, ScrollHandle, SharedString, Task};
use model::InProgress;

use super::{
    binary_file::BinaryFile,
    file::{ConflictFile, Contents},
    finishing::Ending,
    picture,
    settling::Given,
    text_file::TextFile,
};
use crate::{
    changed_files::{FileLayout, Toggled, outline},
    editor::ConflictStep,
};

pub(super) struct Round {
    /// Tells it from the next one. A merge has no next one.
    pub id: Option<SharedString>,
    /// Every file it stopped on, settled or not. They're in [`model::list_order`].
    pub files: Vec<ConflictFile>,
    pub shown: usize,
    /// The folders opened or closed by hand in the list of files.
    pub toggled: Toggled,
    pub scroll: ScrollHandle,
    /// The shown file and the layout when the list last brought that file into view.
    pub followed: Option<(usize, FileLayout)>,
    /// Which way the last step to another file went, and how many there have been.
    pub turned: Option<(ConflictStep, usize)>,
    /// Whether the shown file goes to the first conflict it has left once it's read.
    pub arriving: bool,
    /// Reads the files one after another, the shown one first.
    pub reading: Option<Task<()>>,
    /// What Cmd Z takes back, the latest last.
    pub given: Vec<Given>,
    pub ending: Ending,
    /// How many markers Mark resolved asks about leaving in the shown file, until its second click.
    pub leaving_markers: Option<usize>,
}

impl Round {
    pub fn new(id: Option<SharedString>) -> Self {
        Self {
            id,
            files: Vec::new(),
            shown: 0,
            toggled: Toggled::new(),
            scroll: ScrollHandle::new(),
            followed: None,
            turned: None,
            arriving: true,
            reading: None,
            given: Vec::new(),
            ending: Ending::default(),
            leaving_markers: None,
        }
    }

    /// The [`Self::id`] of the round Git is in now.
    pub fn id_in(in_progress: &InProgress) -> Option<SharedString> {
        match in_progress {
            InProgress::Merge(_) => None,
            InProgress::Rebase(rebasing) => Some(rebasing.stopped()?.sha.clone()),
            InProgress::Settling(settling) => settling.merged.clone(),
        }
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(|file| file.path.as_path())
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

    pub fn text_mut(&mut self, path: &Path) -> Option<&mut TextFile> {
        self.file_mut(path)?.text_mut()
    }

    pub fn binary_mut(&mut self, path: &Path) -> Option<&mut BinaryFile> {
        self.file_mut(path)?.binary_mut()
    }

    pub fn texts(&self) -> impl Iterator<Item = &TextFile> {
        self.files.iter().filter_map(ConflictFile::text)
    }

    /// The shown file when it hasn't been read, or else the first that hasn't.
    pub fn next_unread(&mut self) -> Option<&mut ConflictFile> {
        let at = match self.shown_file().is_some_and(ConflictFile::is_unread) {
            true => self.shown,
            false => self.files.iter().position(ConflictFile::is_unread)?,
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
        self.leaving_markers = None;
        let entries = outline::entries(FileLayout::Tree, self.paths());
        let (from, to) = (Some(self.shown), Some(file));
        outline::moved(&entries, from, to, &mut self.toggled);
        self.shown = file;
    }
}

/// Lets go of the files' pictures, which GPUI keeps until it's told to.
pub(super) fn drop_pictures(files: &[ConflictFile], cx: &mut App) {
    for file in files {
        if let Contents::Binary(binary) = &file.contents {
            binary.images().for_each(|image| picture::let_go(image, cx));
        }
    }
}
