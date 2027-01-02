//! The files each worktree has open as documents, kept in step with the disk and the languages.
//!
//! A document stays open while something holds it, such as the view showing it, or while it has
//! edits that aren't saved or a save to finish. Otherwise it closes, and leaves its language server.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, anyhow};
use futures::{
    FutureExt as _,
    channel::oneshot,
    future::{self, Shared},
};
use gpui::{App, AppContext as _, Context, Entity, EntityId, Task, WeakEntity};
use language::LanguageId;

use super::{Projects, WorktreeState, writes::Touches};
use crate::{
    ChangedFile, Document, DocumentEvent, FileKey, FileVersions, Load, Notice, Notices, Origin,
    Source, document::Contents,
};

/// A file [`Projects::open_document`] has read. Holding it keeps its document open.
#[derive(Clone)]
pub enum Opened {
    Document(Entity<Document>),
    /// It has a binary version, so no lines to show.
    Binary,
}

impl Load<Opened> {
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
    pub fn document(&self, key: &FileKey) -> Option<Entity<Document>> {
        match self.documents.get(key)? {
            Entry::Open { document, .. } => document.upgrade(),
            Entry::Reading(_) => None,
        }
    }

    pub(super) fn open_documents(&self) -> impl Iterator<Item = (&FileKey, Entity<Document>)> {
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

    /// Opens the file `key` names as [`Self::open_files`] does, to be analyzed by its language
    /// server.
    pub fn open_document(
        &mut self,
        worktree: PathBuf,
        key: FileKey,
        cx: &mut Context<Self>,
    ) -> Opening {
        let opening = self
            .open_files(&worktree, &key.source, [key.path], cx)
            .remove(0);
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            if let Some(document) = opened.document() {
                this.update(cx, |this, cx| this.analyze(&worktree, document, cx))
                    .ok();
            }
            opened
        })
        .shared()
    }

    /// Reads both versions of each file at `paths` in `source` as documents: editable when they're
    /// uncommitted, read-only in a commit or when a language server supplies them. A file that's open, or being opened, gives the same
    /// document, and one that failed to open is read again. A document closes once nothing holds
    /// what this gives, unless it has edits to save. None joins its language server before
    /// [`Self::analyze`].
    pub fn open_files(
        &mut self,
        worktree: &Path,
        source: &Source,
        paths: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) -> Vec<Opening> {
        let state = self.worktree(worktree, cx);
        let (mut unread, mut finish) = (Vec::new(), Vec::new());
        let openings = paths.into_iter().map(|path| {
            let key = FileKey {
                source: source.clone(),
                path,
            };
            match state.read(cx).documents.get(&key) {
                Some(Entry::Reading(opening)) => return opening.clone(),
                Some(Entry::Open { document, .. }) => {
                    if let Some(document) = document.upgrade() {
                        return Task::ready(Load::Ready(Opened::Document(document))).shared();
                    }
                }
                None => {}
            }
            let (opened, opening) = oneshot::channel();
            let opening = cx.foreground_executor().spawn(async move {
                let closing = |_| Load::Failed("Tarkka is closing".into());
                opening.await.unwrap_or_else(closing)
            });
            let opening = opening.shared();
            unread.push(key.path.clone());
            finish.push((key.clone(), opened));
            state.update(cx, |state, _| {
                state.documents.insert(key, Entry::Reading(opening.clone()))
            });
            opening
        });
        let openings = openings.collect();
        if unread.is_empty() {
            return openings;
        }
        let read = self.read_versions(worktree, source, unread, cx);
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let versions = read.await.into_iter();
            let contents = versions.map(|versions| versions.map(Contents::new));
            let contents = cx.background_spawn(async move { contents.collect::<Vec<_>>() });
            let contents = contents.await;
            this.update(cx, |this, cx| {
                for ((key, opened), contents) in finish.into_iter().zip(contents) {
                    let file = this.finish_opening(&worktree, key, contents, cx);
                    opened.send(file).ok();
                }
            })
            .ok();
        })
        .detach();
        openings
    }

    /// Lets `document` join its worktree's server for its language, now and whenever that server
    /// changes.
    pub fn analyze(
        &mut self,
        worktree: &Path,
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        document.update(cx, |document, _| document.want_language_server());
        self.attach_language_server(worktree, document, cx);
    }

    /// Makes the document `contents` holds for the file `key` names, or says why it has none.
    fn finish_opening(
        &mut self,
        worktree: &Path,
        key: FileKey,
        contents: Result<Option<Contents>>,
        cx: &mut Context<Self>,
    ) -> Load<Opened> {
        self.update_worktree(worktree, cx, |state, _| state.documents.remove(&key));
        let contents = match contents {
            Ok(Some(contents)) => contents,
            Ok(None) => return Load::Ready(Opened::Binary),
            Err(error) => return Load::failed(&error),
        };
        let (git, languages) = (self.git.clone(), self.languages.clone());
        let document = cx.new(|_| {
            Document::new(
                worktree.to_path_buf(),
                key.clone(),
                contents,
                languages,
                git,
            )
        });
        let saved_in = worktree.to_path_buf();
        cx.subscribe(&document, move |this, _, event, cx| match event {
            DocumentEvent::Saved { created } => {
                let touches = if *created {
                    Touches::Files
                } else {
                    Touches::Git
                };
                this.read_after(saved_in.clone(), touches, cx).detach()
            }
            DocumentEvent::Changed(_) | DocumentEvent::ReadAgain => {}
        })
        .detach();
        if let Some(commit) = document.read(cx).pull_request_commit().cloned() {
            let worktree = worktree.to_path_buf();
            cx.observe_release(&document, move |this, _, cx| {
                this.stop_unused_pull_request_servers(&worktree, &commit, cx)
            })
            .detach();
        }
        self.update_worktree(worktree, cx, |state, cx| state.keep(key, &document, cx));
        Load::Ready(Opened::Document(document))
    }

    pub fn language(&self, path: &Path) -> LanguageId {
        self.languages.resolve(&path.to_string_lossy()).language
    }

    /// Uses `languages` for every document, a commit's too, both those open now and those opened
    /// from now on. One being opened gets the latest when it opens.
    pub fn set_languages(&mut self, languages: Arc<language::Registry>, cx: &mut Context<Self>) {
        self.configured_languages = languages;
        self.follow_languages(cx);
        self.attach_language_servers(cx);
        cx.notify();
    }

    /// Gives each document the languages, with the language servers there are now.
    pub(super) fn follow_languages(&mut self, cx: &mut Context<Self>) {
        self.languages = self.with_language_servers(&self.configured_languages);
        let documents: Vec<_> = self.open_documents(cx).map(|(.., it)| it).collect();
        for document in documents {
            document.update(cx, |document, cx| {
                document.set_languages(self.languages.clone(), cx)
            });
        }
    }

    /// Both versions of each file at `paths` in `source`, following the renames it's known to have.
    /// Those that can't be read are reported together, and each still has its own result.
    fn read_versions(
        &self,
        worktree: &Path,
        source: &Source,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Result<FileVersions>>> {
        if let Source::Supplied { server, file, .. } = source {
            let commit = source.analyzed_in().commit();
            let text = self.supplied_text(worktree, commit, server, file);
            let (title, name) = (couldnt_open(&paths), paths[0].clone());
            return cx.spawn(async move |_, cx| {
                let text = text.await;
                if let Err(error) = &text {
                    let notice = Notice::failed(title, Origin::Language, error);
                    cx.update(|cx| Notices::post(notice, cx));
                }
                vec![text.map(|text| FileVersions::supplied(name, text))]
            });
        }
        let state = self.read_worktree(worktree, cx);
        let renames: HashMap<_, _> = state
            .map_or(&[][..], |state| state.changed_files(source))
            .iter()
            .filter_map(|file| Some((&file.path, file.renamed_from.as_ref()?)))
            .collect();
        let files: Vec<_> = (paths.iter())
            .map(|path| ChangedFile {
                path: path.clone(),
                renamed_from: renames.get(path).copied().cloned(),
            })
            .collect();
        let source = source.clone();
        let read = self.call_git(
            worktree,
            couldnt_open(&paths),
            move |git, worktree, trust| git.versions(worktree, trust, &source, &files),
            cx,
        );
        cx.spawn(async move |_, cx| {
            let versions = match read.await {
                Ok(versions) => versions,
                Err(error) => {
                    return paths.iter().map(|_| Err(anyhow!("{error:#}"))).collect();
                }
            };
            let failed = paths.iter().zip(&versions);
            let (failed, errors): (Vec<_>, Vec<_>) = failed
                .filter_map(|(path, version)| Some((path, version.as_ref().err()?)))
                .unzip();
            if let Some(error) = errors.first() {
                let notice = Notice::failed(couldnt_open(&failed), Origin::Git, error);
                cx.update(|cx| Notices::post(notice, cx));
            }
            versions
        })
    }

    /// Reads each open file in `worktree` from a source `which` picks again, for its document to
    /// follow the disk and Git, which one a language server supplies doesn't. Ends once each of them
    /// has.
    pub(super) fn refresh_documents(
        &mut self,
        worktree: &Path,
        which: impl Fn(&Source) -> bool,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(state) = self.read_worktree(worktree, cx) else {
            return Task::ready(());
        };
        let mut open: HashMap<Source, Vec<_>> = HashMap::new();
        let follows = |key: &FileKey| key.as_supplied().is_none() && which(&key.source);
        for (key, document) in state.open_documents().filter(|(key, _)| follows(key)) {
            let files = open.entry(key.source.clone()).or_default();
            files.push((key.path.clone(), document));
        }
        let refreshes = open.into_iter().map(|(source, files)| {
            let (paths, documents): (Vec<_>, Vec<_>) = files
                .into_iter()
                .map(|(path, document)| {
                    let stamp = document.update(cx, |document, _| document.start_refresh());
                    (path, (stamp, document.downgrade()))
                })
                .unzip();
            let read = self.read_versions(worktree, &source, paths, cx);
            let worktree = worktree.to_path_buf();
            cx.spawn(async move |this, cx| {
                for ((stamp, document), versions) in documents.into_iter().zip(read.await) {
                    let (Some(document), Ok(versions)) = (document.upgrade(), versions) else {
                        continue;
                    };
                    document.update(cx, |document, cx| document.refresh(stamp, versions, cx));
                    this.update(cx, |this, cx| {
                        // A file that's back on disk is analyzed again.
                        this.attach_language_server(&worktree, &document, cx);
                        if document.read(cx).wants_blame() {
                            this.follow_blame(&worktree, &document, cx);
                        }
                    })
                    .ok();
                }
            })
        });
        let refreshes = future::join_all(refreshes.collect::<Vec<_>>());
        cx.spawn(async move |_, _| {
            refreshes.await;
        })
    }
}

fn couldnt_open(paths: &[impl AsRef<Path>]) -> String {
    match paths {
        [path] => format!("Couldn't open {}", path.as_ref().display()),
        paths => format!("Couldn't open {} files", paths.len()),
    }
}

#[cfg(test)]
mod tests;
