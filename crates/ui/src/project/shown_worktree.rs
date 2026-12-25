//! The worktree a project view shows, which the view and its panels share: where it is, whose it
//! is, and what's read of it.

use std::{path::PathBuf, sync::Arc};

use gpui::{App, Context, Entity, EventEmitter, SharedString, Window};
use model::{
    Changes, FileChange, FileKey, Finished, GitWork, Head, Operation, ProjectId, Projects, Source,
    WorktreeFiles, WorktreeState,
};
use settings::Scope;

use super::trust_wanted::TrustWanted;

#[derive(Clone)]
pub(crate) struct ShownWorktree {
    pub projects: Entity<Projects>,
    pub project: ProjectId,
    /// The project's main worktree or a linked one.
    pub path: PathBuf,
    /// What's read and opened in the worktree.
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
        Scope::Project(self.project.0)
    }

    /// The branch checked out in the worktree, or none when its head is detached.
    pub fn branch(&self, cx: &App) -> Option<SharedString> {
        let projects = self.projects.read(cx);
        projects.branch(self.project, &self.path).cloned()
    }

    /// What the worktree has checked out.
    pub fn head(&self, cx: &App) -> Option<Head> {
        let projects = self.projects.read(cx);
        projects.head(self.project, &self.path).cloned()
    }

    /// The worktree's changes as cached, or none until they've been read. Shared with the cache,
    /// so this copies no files.
    pub fn changes(&self, cx: &App) -> Arc<Changes> {
        let state = self.state.read(cx);
        state.changes().cloned().unwrap_or_default()
    }

    /// Whether Git is at `work` in the worktree, which lasts until its changes are read again.
    pub fn is_running(&self, work: GitWork, cx: &App) -> bool {
        let operation = Operation::git(&self.path, work);
        self.projects.read(cx).running(&operation)
    }

    /// Whether `finished` is a rebase here that Git went on with, as far as it could.
    pub fn went_on(&self, finished: &Finished) -> bool {
        finished.operation == Operation::git(&self.path, GitWork::ContinueRebase)
    }

    /// The worktree's files as cached, or none until they've been read.
    pub fn files(&self, cx: &App) -> Option<Arc<WorktreeFiles>> {
        self.state.read(cx).files().cloned()
    }

    /// The change to the file `key` names. An uncommitted file with no changes, opened from the
    /// Files panel, has an empty one.
    pub fn file(&self, key: &FileKey, cx: &App) -> Option<FileChange> {
        let state = self.state.read(cx);
        if let Some(change) = state.changes().and_then(|changes| changes.find(key)) {
            return Some(change.clone());
        }
        let listed = (state.files()).is_some_and(|files| files.files.contains(&key.path));
        (key.source == Source::Uncommitted && listed).then(|| FileChange::at(key.path.clone()))
    }

    /// Whether the repository is trusted, so it may be changed. Otherwise the window asks for
    /// trust, even before the list of trusted repositories is read, and once it's given does
    /// `act` in place of what the caller stops. By then the worktree is read again, so `act`
    /// decides afresh from what's in it.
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

    /// Has the window ask for trust, and then do `act`, as [`Self::trusted_or_ask`] does.
    pub fn ask_trust_to<T: EventEmitter<TrustWanted>>(
        &self,
        cx: &mut Context<T>,
        act: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) {
        cx.emit(TrustWanted::to(cx.weak_entity(), act));
    }
}
