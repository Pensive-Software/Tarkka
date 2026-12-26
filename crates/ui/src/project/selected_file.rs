//! The file the main view shows, which only it sets, and which the panels beside it mark.

use std::path::Path;

use gpui::{Context, EventEmitter};
use model::{FileKey, Source};

#[derive(Default)]
pub(crate) struct SelectedFile {
    key: Option<FileKey>,
}

pub(crate) struct SelectionMoved {
    pub from: Option<FileKey>,
}

impl EventEmitter<SelectionMoved> for SelectedFile {}

impl SelectedFile {
    pub fn key(&self) -> Option<&FileKey> {
        self.key.as_ref()
    }

    /// `None` for a commit's file.
    pub fn uncommitted(&self) -> Option<&Path> {
        let key = self.key.as_ref()?;
        (key.source == Source::Uncommitted).then_some(key.path.as_path())
    }

    pub fn set(&mut self, key: Option<FileKey>, cx: &mut Context<Self>) {
        if self.key != key {
            let from = std::mem::replace(&mut self.key, key);
            cx.emit(SelectionMoved { from });
            cx.notify();
        }
    }
}
