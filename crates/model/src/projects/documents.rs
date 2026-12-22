//! The files each worktree has open as documents, kept in step with the disk and the languages.
//!
//! A document stays open while something holds it, such as the view showing it, or while it has
//! edits that aren't saved or a save to finish. Otherwise it closes, and leaves its language server.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use futures::{
    FutureExt as _,
    future::{self, Shared},
};
use gpui::{App, AppContext as _, Context, Entity, EntityId, Task, WeakEntity};

use super::{Projects, WorktreeState};
use crate::{Document, DocumentEvent, FileKey, FileVersions, Load, Source, document::Contents};

/// A file [`Projects::open_document`] has read. Holding it keeps its document open.
#[derive(Clone)]
pub enum Opened {
    Document(Entity<Document>),
    /// It has a binary version, so no lines to show.
    Binary,
}

impl Load<Opened> {
    /// The document, once the file is read as one.
    pub fn document(&self) -> Option<&Entity<Document>> {
        match self {
            Load::Ready(Opened::Document(document)) => Some(document),
            _ => None,
        }
    }
}

/// What [`Projects::open_document`] gives each caller: the file once it's read.
pub type Opening = Shared<Task<Load<Opened>>>;

/// A file in a worktree's documents.
pub(super) enum Entry {
    /// Being read, so a second request waits for the same document.
    Reading(Opening),
    Open {
        document: WeakEntity<Document>,
        /// Held while it has edits that aren't saved or a save to finish, which closing it would
        /// lose.
        unsaved: Option<Entity<Document>>,
    },
}

impl WorktreeState {
    /// The file `key` names, while it's open as a document.
    pub fn document(&self, key: &FileKey) -> Option<Entity<Document>> {
        match self.documents.get(key)? {
            Entry::Open { document, .. } => document.upgrade(),
            Entry::Reading(_) => None,
        }
    }

    fn open_documents(&self) -> impl Iterator<Item = (&FileKey, Entity<Document>)> {
        self.documents
            .iter()
            .filter_map(|(key, entry)| match entry {
                Entry::Open { document, .. } => Some((key, document.upgrade()?)),
                Entry::Reading(_) => None,
            })
    }

    /// Keeps `document` as the file `key` names, holding it while it has edits that aren't saved
    /// or a save to finish, and forgetting it once it closes.
    fn keep(&mut self, key: FileKey, document: &Entity<Document>, cx: &mut Context<Self>) {
        cx.observe(document, {
            let key = key.clone();
            move |this, document, cx| this.hold_unsaved(&key, document, cx)
        })
        .detach();
        cx.observe_release(document, {
            let (key, released) = (key.clone(), document.entity_id());
            move |this, _, _| this.forget_closed(&key, released)
        })
        .detach();
        let document = document.downgrade();
        let unsaved = None;
        self.documents
            .insert(key, Entry::Open { document, unsaved });
    }

    /// Holds `document` while it has edits that aren't saved or a save to finish, and lets go
    /// once it has neither.
    fn hold_unsaved(&mut self, key: &FileKey, document: Entity<Document>, cx: &App) {
        let unsaved = {
            let document = document.read(cx);
            document.is_dirty() || document.is_saving()
        };
        if let Some(Entry::Open { unsaved: held, .. }) = self.documents.get_mut(key) {
            *held = unsaved.then_some(document);
        }
    }

    /// Forgets the document `released` was, unless the file was opened again since.
    fn forget_closed(&mut self, key: &FileKey, released: EntityId) {
        if matches!(
            self.documents.get(key),
            Some(Entry::Open { document, .. }) if document.entity_id() == released
        ) {
            self.documents.remove(key);
        }
    }
}

impl Projects {
    /// The documents open, with the worktree each is in.
    pub(super) fn open_documents<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = (&'a Path, &'a FileKey, Entity<Document>)> {
        self.worktrees.iter().flat_map(|(worktree, state)| {
            state
                .read(cx)
                .open_documents()
                .map(|(key, document)| (worktree.as_path(), key, document))
        })
    }

    /// Reads both versions of the file `key` names, off the UI thread, as a document: editable
    /// when it's uncommitted, read-only in a commit. A file that's open, or being opened, gives
    /// the same document, and one that failed to open is read again. The document closes once
    /// nothing holds what this gives, unless it has edits to save.
    pub fn open_document(
        &mut self,
        worktree: PathBuf,
        key: FileKey,
        cx: &mut Context<Self>,
    ) -> Opening {
        let state = self.read_worktree(&worktree, cx);
        match state.and_then(|state| state.documents.get(&key)) {
            Some(Entry::Reading(opening)) => return opening.clone(),
            Some(Entry::Open { document, .. }) => {
                if let Some(document) = document.upgrade() {
                    return Task::ready(Load::Ready(Opened::Document(document))).shared();
                }
            }
            None => {}
        }
        let read = self.read_versions(&worktree, &key, cx);
        let opening = cx
            .spawn({
                let (worktree, key) = (worktree.clone(), key.clone());
                async move |this, cx| {
                    let contents = match read.await {
                        Ok(versions) => Ok(cx
                            .background_executor()
                            .spawn(async move { Contents::new(versions) })
                            .await),
                        Err(error) => Err(error),
                    };
                    this.update(cx, |this, cx| {
                        this.finish_opening(worktree, key, contents, cx)
                    })
                    .unwrap_or_else(|_| Load::Failed("Tarkka is closing".into()))
                }
            })
            .shared();
        self.update_worktree(&worktree, cx, |state, _| {
            state.documents.insert(key, Entry::Reading(opening.clone()))
        });
        opening
    }

    /// Makes the document `contents` holds for the file `key` names, or says why it has none.
    fn finish_opening(
        &mut self,
        worktree: PathBuf,
        key: FileKey,
        contents: Result<Option<Contents>>,
        cx: &mut Context<Self>,
    ) -> Load<Opened> {
        self.update_worktree(&worktree, cx, |state, _| state.documents.remove(&key));
        let contents = match contents {
            Ok(Some(contents)) => contents,
            Ok(None) => return Load::Ready(Opened::Binary),
            Err(error) => return Load::failed(&error),
        };
        let git = self.git.clone();
        let document = cx.new(|cx| {
            let mut document = Document::new(worktree.clone(), key.clone(), contents, git);
            document.set_languages(self.languages.clone(), cx);
            document
        });
        let changes_in = worktree.clone();
        cx.subscribe(&document, move |this, _, event, cx| match event {
            DocumentEvent::Saved => this.read_changes(changes_in.clone(), cx).detach(),
            DocumentEvent::Changed(_) => {}
        })
        .detach();
        self.update_worktree(&worktree, cx, |state, cx| state.keep(key, &document, cx));
        self.attach_language_server(&worktree, &document, cx);
        Load::Ready(Opened::Document(document))
    }

    /// Replaces the programmatic catalog for existing and future documents,
    /// including commits. In-flight opens use the latest catalog when published.
    pub fn set_languages(&mut self, languages: Arc<language::Registry>, cx: &mut Context<Self>) {
        self.languages = self.with_language_servers(&languages);
        self.configured_languages = languages;
        let documents: Vec<_> = self.open_documents(cx).map(|(.., it)| it).collect();
        for document in documents {
            document.update(cx, |document, cx| {
                document.set_languages(self.languages.clone(), cx)
            });
        }
        self.attach_language_servers(cx);
        cx.notify();
    }

    /// Both versions of the file `key` names, following a rename in the changes list.
    fn read_versions(
        &self,
        worktree: &Path,
        key: &FileKey,
        cx: &mut Context<Self>,
    ) -> Task<Result<FileVersions>> {
        let renamed_from = self
            .changes(worktree, cx)
            .and_then(|changes| changes.find(key))
            .and_then(|file| file.renamed_from.clone());
        let key = key.clone();
        let title = format!("Couldn't open {}", key.path.display());
        self.call_git(
            worktree,
            title,
            move |git, worktree, trust| {
                git.versions(worktree, trust, &key, renamed_from.as_deref())
            },
            cx,
        )
    }

    /// Reads each open file in `worktree` from a source `which` picks again, for its document to
    /// follow the disk and Git. Ends once each of them has.
    pub(super) fn refresh_documents(
        &mut self,
        worktree: &Path,
        which: impl Fn(&Source) -> bool,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(state) = self.read_worktree(worktree, cx) else {
            return Task::ready(());
        };
        let open: Vec<_> = (state.open_documents())
            .filter(|(key, _)| which(&key.source))
            .map(|(key, document)| (key.clone(), document))
            .collect();
        let refreshes = open.into_iter().map(|(key, document)| {
            let stamp = document.update(cx, |document, _| document.start_refresh());
            let document = document.downgrade();
            let read = self.read_versions(worktree, &key, cx);
            let worktree = worktree.to_path_buf();
            cx.spawn(async move |this, cx| {
                let Ok(versions) = read.await else {
                    return;
                };
                let Some(document) = document.upgrade() else {
                    return;
                };
                document.update(cx, |document, cx| document.refresh(stamp, versions, cx));
                // A file that's back on disk is analyzed again.
                this.update(cx, |this, cx| {
                    this.attach_language_server(&worktree, &document, cx)
                })
                .ok();
            })
        });
        let refreshes = future::join_all(refreshes.collect::<Vec<_>>());
        cx.spawn(async move |_, _| {
            refreshes.await;
        })
    }
}

#[cfg(test)]
mod tests;
