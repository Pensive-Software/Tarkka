//! The worktree a project view shows, which the view and its panels share: where it is, whose it
//! is, and what's read of it.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, Context, Entity, EventEmitter, SharedString, Window};
use model::{
    Changes, Desktop, FileChange, FileKey, Finished, GitWork, Head, OpenedFolders, Operation,
    ProjectId, Projects, Source, WorktreeFiles, WorktreeState,
};
use settings::Scope;

use super::{Control, trust_wanted::TrustWanted};

#[derive(Clone)]
pub(crate) struct ShownWorktree {
    pub projects: Entity<Projects>,
    pub project: ProjectId,
    /// The main worktree or a linked one.
    pub path: PathBuf,
    pub state: Entity<WorktreeState>,
}

impl ShownWorktree {
    pub fn new(
        projects: Entity<Projects>,
        project: ProjectId,
        path: PathBuf,
        cx: &mut App,
    ) -> Self {
        let state = projects.update(cx, |projects, cx| projects.worktree(&path, cx));
        Self {
            projects,
            project,
            path,
            state,
        }
    }

    pub fn scope(&self) -> Scope {
        Scope::Project(self.project)
    }

    /// `None` when its head is detached.
    pub fn branch(&self, cx: &App) -> Option<SharedString> {
        let projects = self.projects.read(cx);
        projects.branch(self.project, &self.path).cloned()
    }

    pub fn head(&self, cx: &App) -> Option<Head> {
        let projects = self.projects.read(cx);
        projects.head(self.project, &self.path).cloned()
    }

    /// Empty until they've been read. Shared with the cache, so this copies no files.
    pub fn changes(&self, cx: &App) -> Arc<Changes> {
        let state = self.state.read(cx);
        state.changes().cloned().unwrap_or_default()
    }

    /// Where ours and theirs come from, as [`InProgress::sides`] says. `None` while Git isn't
    /// partway through anything.
    pub fn side_places(&self, cx: &App) -> Option<[SharedString; 2]> {
        let changes = self.changes(cx);
        let in_progress = changes.in_progress.as_ref()?;
        Some(in_progress.sides(self.branch(cx).as_ref()))
    }

    /// Whether Git is at work here that `control` starts, from any window. It lasts until the
    /// changes are read again.
    pub fn is_running(&self, control: Control, cx: &App) -> bool {
        let projects = self.projects.read(cx);
        GitWork::ALL.into_iter().any(|work| {
            Control::starting(work) == control
                && projects.running(&Operation::git(&self.path, work))
        })
    }

    /// The control that starts the work that `finished`, if it ran here.
    pub fn finished(&self, finished: &Finished) -> Option<Control> {
        match &finished.operation {
            Operation::Git { worktree, work } if *worktree == self.path => {
                Some(Control::starting(*work))
            }
            _ => None,
        }
    }

    /// `None` until they've been read.
    pub fn files(&self, cx: &App) -> Option<Arc<WorktreeFiles>> {
        self.state.read(cx).files().cloned()
    }

    pub fn opened_folders(&self, cx: &App) -> Arc<OpenedFolders> {
        self.state.read(cx).opened_folders().clone()
    }

    /// An uncommitted file with no changes, opened from the Files panel, has an empty one, and so
    /// does a file a language server supplies.
    pub fn file(&self, key: &FileKey, cx: &App) -> Option<FileChange> {
        if key.as_supplied().is_some() {
            return Some(FileChange::at(key.path.clone()));
        }
        let state = self.state.read(cx);
        let mut changed = state.changed_files(&key.source).iter();
        if let Some(change) = changed.find(|file| file.path == key.path) {
            return Some(change.clone());
        }
        let listed = (state.files()).is_some_and(|files| files.has_file(&key.path));
        (key.source == Source::Uncommitted && listed).then(|| FileChange::at(key.path.clone()))
    }

    /// What a menu calls opening the file or folder at `path` in the file manager. `None` when it
    /// isn't on disk, such as a commit's file that's gone since, or there's no file manager.
    pub fn open_in_file_manager_label(&self, path: &Path, cx: &App) -> Option<SharedString> {
        let file_manager = Desktop::global(cx).file_manager?;
        let on_disk = self.is_on_disk(path, cx);
        on_disk.then(|| format!("Open in {}", file_manager.name).into())
    }

    /// Whether a file or folder is at `path`, as far as the changes and the list of files tell.
    pub fn is_on_disk(&self, path: &Path, cx: &App) -> bool {
        (self.changes(cx).file(path))
            .and_then(FileChange::is_on_disk)
            .unwrap_or_else(|| self.files(cx).is_some_and(|files| files.has(path)))
    }

    /// `path` is relative to the worktree.
    pub fn open_in_file_manager(&self, path: &Path, cx: &App) {
        Desktop::global(cx).open_in_file_manager(&self.path.join(path), cx);
    }

    /// Returns whether the caller may change the repository. Otherwise the window asks for trust,
    /// and does `act` once it's given. The worktree is read again by then, so `act` must decide
    /// afresh from what's in it.
    pub fn trusted_or_ask<T: EventEmitter<TrustWanted>>(
        &self,
        cx: &mut Context<T>,
        act: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> bool {
        let trusted = self.trusted(cx);
        if !trusted {
            self.ask_trust_to(cx, act);
        }
        trusted
    }

    pub fn trusted(&self, cx: &App) -> bool {
        self.projects.read(cx).trusts(self.project) == Some(true)
    }

    /// Asks without checking for trust first.
    pub fn ask_trust_to<T: EventEmitter<TrustWanted>>(
        &self,
        cx: &mut Context<T>,
        act: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) {
        cx.emit(TrustWanted::to(cx.weak_entity(), act));
    }
}

#[cfg(test)]
mod tests;
