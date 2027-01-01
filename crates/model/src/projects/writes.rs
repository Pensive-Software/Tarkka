//! Git commands that change a repository, one at a time, each followed by a read of what it may
//! have changed.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use futures::{FutureExt as _, channel::oneshot};
use gpui::{App, AsyncApp, Context, SharedString, Task, WeakEntity};

use super::{
    GitWork, Operation, ProjectId, Projects, Trust, WorktreeState,
    operations::{Described, Says},
};
use crate::{
    Changes, Checkout, ConflictSide, Document, Failure, FileChange, GitBackend, Load, Merged,
    Notice, Notices, Origin, Prompts, Reconcile, Severity, Version, list_order,
};

/// How long a fetch in the background waits after the last one.
const BACKGROUND_FETCH_EVERY: Duration = Duration::from_secs(5 * 60);

/// What a write can change, so what's read again after it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Touches {
    /// Only what Git keeps, such as the index and the branches. A commit counts, although a hook
    /// can add a file, since listing the files can be slow in a big repository.
    Git,
    /// Which files are in the worktree too, another worktree inside it included.
    Files,
}

impl WorktreeState {
    /// Runs `change` on the cached changes, ahead of a write that makes it in Git's index, or
    /// returns false before they're read. Until that write is done a read finds the index as it
    /// was, so it's dropped, and the one after the write takes its place.
    fn show(&mut self, change: impl FnOnce(&mut Changes)) -> bool {
        let Some(Load::Ready(changes)) = self.changes.as_mut() else {
            return false;
        };
        self.reads.advance();
        self.unwritten += 1;
        change(Arc::make_mut(changes));
        true
    }
}

impl Projects {
    /// Stages all of the uncommitted file at `path`, or unstages it. The cached changes show it
    /// at once. Then Git's index is written, after any write before it, and the changes are read
    /// again, so they end up as Git has them even when the write fails.
    ///
    /// Staging is how Git records a conflict as settled, so a file that
    /// [stages by settling](Changes::stages_by_settling) is the caller's to leave out.
    pub fn set_staged(
        &mut self,
        worktree: &Path,
        path: &Path,
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        self.write_staging(worktree, &[path.to_path_buf()], staged, cx);
    }

    /// [`Self::set_staged`] for every uncommitted file but the ones that
    /// [stage by settling](Changes::stages_by_settling), one by one. Returns those still
    /// conflicted when staging. Unstaging leaves out what the merge or the rebase brought in too,
    /// which its commit needs.
    pub fn set_all_staged(
        &mut self,
        worktree: &Path,
        staged: bool,
        cx: &mut Context<Self>,
    ) -> Vec<PathBuf> {
        let Some(changes) = self.changes(worktree, cx) else {
            return Vec::new();
        };
        let files = changes.uncommitted.iter();
        let (stopped_on, others): (Vec<_>, Vec<_>) = files
            .filter(|file| staged || file.merged_in.is_none())
            .partition(|file| changes.stages_by_settling(&file.path));
        let paths = |files: Vec<&FileChange>| files.iter().map(|it| it.path.clone()).collect();
        let others: Vec<_> = paths(others);
        let conflicted = stopped_on
            .into_iter()
            .filter(|file| staged && file.is_conflicted());
        let conflicted = paths(conflicted.collect());
        if !others.is_empty() {
            self.write_staging(worktree, &others, staged, cx);
        }
        conflicted
    }

    /// Stages the conflicted file at `path` whatever is in it, which records its conflicts as
    /// settled. The caller has checked it for markers.
    pub fn mark_resolved(&mut self, worktree: &Path, path: &Path, cx: &mut Context<Self>) {
        self.write_staging(worktree, &[path.to_path_buf()], true, cx);
    }

    /// Settles the conflicted file at `path` by deleting it, for one that a side deleted.
    pub fn resolve_by_deleting(&mut self, worktree: &Path, path: &Path, cx: &mut Context<Self>) {
        let deleted = path.to_path_buf();
        self.write_index(
            worktree,
            format!("Couldn't delete {}", path.display()),
            Touches::Files,
            |changes| changes.delete_file(path),
            move |git, worktree, trust| git.delete_file(worktree, trust, &deleted),
            cx,
        );
    }

    /// Deletes the file or folder at `path`. Open files there are saved first, so none has edits
    /// left that a later save would bring it back with, and nothing is deleted if one can't be.
    pub fn delete(
        &mut self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let unsaved = self.unsaved_files(worktree, cx).into_iter();
        let unsaved = unsaved.map(|document| document.read(cx).key().path.clone());
        let unsaved = unsaved
            .filter(|unsaved| unsaved.starts_with(path))
            .collect();
        let saved = self.save_as_staged(worktree, unsaved, cx);
        let title = SharedString::from(format!("Couldn't delete {}", path.display()));
        let failure = Failure::from(title.clone());
        let path = path.to_path_buf();
        self.write_after(
            async move |this, cx| {
                let saved = saved(this, cx).await;
                if let Err(unsaved) = &saved {
                    let notice = Notice::failed(title, Origin::Git, unsaved);
                    cx.update(|cx| Notices::post(notice, cx));
                }
                saved
            },
            worktree,
            failure,
            Touches::Files,
            cx,
            move |git, worktree, trust| git.delete_file(worktree, trust, &path),
        )
    }

    /// Settles the conflicted file at `path` by taking all of it from `side`, over what's on disk.
    pub fn take_side(
        &mut self,
        worktree: &Path,
        path: &Path,
        side: ConflictSide,
        cx: &mut Context<Self>,
    ) {
        let taken = path.to_path_buf();
        self.write_index(
            worktree,
            format!("Couldn't settle {}", path.display()),
            Touches::Files,
            |changes| changes.set_staged_paths(&[path.to_path_buf()], true),
            move |git, worktree, trust| git.take_side(worktree, trust, &taken, side),
            cx,
        );
    }

    /// Makes the file at `path` conflicted again after it was settled, in a merge or a rebase
    /// that's left to finish. It stays as it is on disk, or goes back to what it `had` before it
    /// was settled.
    pub fn reopen_conflict(
        &mut self,
        worktree: &Path,
        path: &Path,
        had: Option<Version>,
        cx: &mut Context<Self>,
    ) {
        let reopened = path.to_path_buf();
        self.write_index(
            worktree,
            "Couldn't reopen the conflict",
            Touches::Files,
            |changes| changes.reopen_conflict(path),
            move |git, worktree, trust| {
                git.reopen_conflict(worktree, trust, &reopened)?;
                // Git brings back its own copy, without edits no commit has.
                match had.as_ref().and_then(Version::bytes) {
                    Some(contents)
                        if git.read_file(worktree, &reopened)?.bytes() != Some(contents) =>
                    {
                        git.write_file(worktree, &reopened, contents)
                    }
                    _ => Ok(()),
                }
            },
            cx,
        );
    }

    /// Puts the file at `path` back as Git left it, conflicted, over what's on disk and what's typed
    /// in it. The task ends once the changes and the file are read again. When Git refuses, what's
    /// typed stays.
    pub fn restart_conflict(
        &mut self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let title = format!("Couldn't start {} over", path.display());
        let document = self.uncommitted_document(worktree, path, cx);
        if let Some(document) = &document {
            // An auto-save still waiting would come due while Git writes the file.
            document.update(cx, |document, cx| document.save(cx));
        }
        let path = path.to_path_buf();
        let restarted = self.write(
            worktree,
            title.into(),
            Touches::Files,
            cx,
            move |git, worktree, trust| git.restart_conflict(worktree, trust, &path),
        );
        cx.spawn(async move |_, cx| {
            restarted.await?;
            if let Some(document) = document {
                document.update(cx, Document::revert).await;
            }
            Ok(())
        })
    }

    fn write_staging(
        &mut self,
        worktree: &Path,
        paths: &[PathBuf],
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        let title = if staged {
            "Couldn't stage"
        } else {
            "Couldn't unstage"
        };
        let Some(changes) = self.changes(worktree, cx) else {
            return;
        };
        let pathspecs = changes.staging_pathspecs(paths, staged);
        self.write_index(
            worktree,
            title,
            Touches::Git,
            |changes| changes.set_staged_paths(paths, staged),
            move |git, worktree, trust| git.set_staged(worktree, trust, &pathspecs, staged),
            cx,
        );
    }

    /// Shows a change to Git's index in the cached changes with `show`, then makes it with
    /// `write`, after any write before it, and reads what it `touches` again. Nothing is written
    /// before the changes are first read.
    fn write_index(
        &mut self,
        worktree: &Path,
        failure: impl Into<Failure>,
        touches: Touches,
        show: impl FnOnce(&mut Changes),
        write: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let state = self.worktree(worktree, cx);
        let shown = state.update(cx, |state, cx| {
            let shown = state.show(show);
            if shown {
                cx.notify();
            }
            shown
        });
        if !shown {
            return;
        }
        // Deleting the worktree drops its state, and one added there since counts its own writes.
        let state = state.downgrade();
        let (worktree, failure) = (worktree.to_path_buf(), failure.into());
        self.writes.push(
            async move |this, cx| {
                let Some(written) = Self::run_git(&this, &worktree, failure, write, cx).await
                else {
                    return;
                };
                // The backend reports a write Git refused. The read shows what Git has either way.
                written.ok();
                let read = this.update(cx, |this, cx| {
                    state.update(cx, |state, _| state.unwritten -= 1).ok();
                    this.read_after(worktree, touches, cx)
                });
                if let Ok(read) = read {
                    read.await.ok();
                }
            },
            cx,
        );
    }

    /// Commits what's staged in `worktree` with `message`, once the files at `unsaved` are saved. A
    /// failure, such as nothing staged, is reported and returned. A second commit while one runs is
    /// refused, so its message is never taken for the first's.
    pub fn commit(
        &mut self,
        worktree: &Path,
        message: String,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.save_then_work(
            |()| Says::Done,
            worktree,
            GitWork::Commit.about(message.lines().next().map(str::to_owned)),
            unsaved,
            cx,
            move |git, worktree, trust| git.commit(worktree, trust, &message),
        )
    }

    /// Downloads what `worktree`'s remotes have, so its changes and its project's branches say
    /// how far behind they are. Git may ask for a password. Returns whether a remote branch moved.
    pub fn fetch(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<bool>> {
        let project = self.project_at(worktree);
        let fetch = self.write_work(worktree, GitWork::Fetch, cx, |git, worktree, trust| {
            git.fetch(worktree, trust, Prompts::Allowed)
        });
        cx.spawn(async move |this, cx| {
            let moved = fetch.await?;
            let Some(project) = project else {
                return Ok(moved);
            };
            let read = this.update(cx, |this, cx| {
                this.note_fetched(project);
                moved.then(|| this.read_repository(project, cx))
            })?;
            if let Some(read) = read {
                read.await.ok();
            }
            Ok(moved)
        })
    }

    /// When a fetch of `project` last finished, the user's or a background one, which is how
    /// old its remote branches may be. None until one has.
    pub fn fetched(&self, project: ProjectId) -> Option<SystemTime> {
        self.project_state(project)?.fetch_finished
    }

    fn note_fetched(&mut self, project: ProjectId) {
        self.project_state_mut(project).fetch_finished = Some(self.now());
    }

    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn insert_fetched(&mut self, project: ProjectId, at: SystemTime) {
        self.project_state_mut(project).fetch_finished = Some(at);
    }

    /// Keeps the writes made from now on waiting until what it gives is dropped.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn hold_writes(&mut self, cx: &mut Context<Self>) -> oneshot::Sender<()> {
        let (hold, held) = oneshot::channel();
        self.writes.push(
            async move |_, _| {
                held.await.ok();
            },
            cx,
        );
        hold
    }

    /// [`Self::fetch`] that the user didn't ask for, skipped in a repository that isn't trusted,
    /// that Tarkka fetched in the last five minutes, or where the user's own work is talking to
    /// the remotes. It runs beside the writes rather than in line with them, so a slow remote
    /// never holds up a commit, but the user's fetch, pull or push waits for it. Git asks for no
    /// password, and a failure is held for the badge without a toast, in place of the last one.
    /// The changes and branches are only read again when a remote branch moved.
    pub fn fetch_in_background(&mut self, worktree: &Path, cx: &mut Context<Self>) {
        let Some(project) = self.project_at(worktree) else {
            return;
        };
        if self.trust(worktree) != Trust::Trusted || self.reaching_remote(project) {
            return;
        }
        let now = self.now();
        let state = self.project_states.entry(project).or_default();
        let since = state.fetched.and_then(|at| now.duration_since(at).ok());
        if since.is_some_and(|since| since < BACKGROUND_FETCH_EVERY) {
            return;
        }
        state.fetched = Some(now);
        let fetch = self.call_git(
            worktree,
            Failure::quiet("Couldn't fetch in the background"),
            |git, worktree, trust| git.fetch(worktree, trust, Prompts::Never),
            cx,
        );
        let fetching = cx
            .spawn(async move |this, cx| {
                let moved = fetch.await;
                if moved.is_ok() {
                    this.update(cx, |this, _| this.note_fetched(project)).ok();
                }
                moved.unwrap_or(false)
            })
            .shared();
        let state = self.project_states.entry(project).or_default();
        state.fetching = Some(fetching.clone());
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            if !fetching.await {
                return;
            }
            let reads = this.update(cx, |this, cx| {
                (
                    this.read_changes(worktree, cx),
                    this.read_repository(project, cx),
                )
            });
            if let Ok((changes, branches)) = reads {
                changes.await.ok();
                branches.await.ok();
            }
        })
        .detach();
    }

    /// Whether the user's fetch, pull or push is running or waiting in one of `project`'s
    /// worktrees.
    fn reaching_remote(&self, project: ProjectId) -> bool {
        let Some(project) = self.project(project) else {
            return false;
        };
        let worktrees = &project.repository.worktrees;
        self.running.iter().any(|operation| match operation {
            Operation::Git { worktree, work } => {
                work.reaches_remote() && worktrees.iter().any(|it| &it.path == worktree)
            }
            _ => false,
        })
    }

    /// Moves `worktree`'s branch up to its upstream, refusing to merge or rebase. Returns whether
    /// it moved.
    pub fn pull(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<bool>> {
        let work = GitWork::Pull.about(self.pulled_from(worktree, cx));
        self.write_work_saying(moved_says, worktree, work, cx, |git, worktree, trust| {
            git.pull(worktree, trust)
        })
    }

    /// Brings an upstream `worktree`'s branch has diverged from into it, by a merge or a rebase.
    /// Stopping on conflicts isn't a failure, and the changes then show what's left to finish, which
    /// is the caller's to show.
    pub fn pull_with(
        &mut self,
        worktree: &Path,
        how: Reconcile,
        cx: &mut Context<Self>,
    ) -> Task<Result<Merged>> {
        self.write_work_saying(
            merge_says,
            worktree,
            GitWork::Pull.about(self.pulled_from(worktree, cx)),
            cx,
            move |git, at, trust| git.pull_with(at, trust, how),
        )
    }

    /// Goes on with the rebase left to finish in `worktree`, once the files at `unsaved` are saved.
    /// Stopping again on the next commit that conflicts isn't a failure, as in
    /// [`Self::pull_with`].
    pub fn continue_rebase(
        &mut self,
        worktree: &Path,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Merged>> {
        self.save_then_work(
            merge_says,
            worktree,
            GitWork::ContinueRebase,
            unsaved,
            cx,
            |git, worktree, trust| git.continue_rebase(worktree, trust),
        )
    }

    /// Puts `worktree` and its branch back as they were before the rebase left to finish.
    pub fn abort_rebase(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.write_work(
            worktree,
            GitWork::AbortRebase,
            cx,
            |git, worktree, trust| git.abort_rebase(worktree, trust),
        )
    }

    /// Sends `worktree`'s commits to its upstream, setting one up when there's none. Returns
    /// false when there was nothing to send.
    pub fn push(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<bool>> {
        // Work still running there may change how many commits it sends.
        let pushed = (self.changes(worktree, cx))
            .filter(|_| !self.is_working(worktree))
            .and_then(|it| pushed(it));
        let work = GitWork::Push.about(pushed);
        self.write_work_saying(moved_says, worktree, work, cx, |git, worktree, trust| {
            git.push(worktree, trust)
        })
    }

    fn is_working(&self, worktree: &Path) -> bool {
        let mut at = self.running.iter().filter_map(Operation::worktree);
        at.any(|at| at == worktree)
    }

    fn pulled_from(&self, worktree: &Path, cx: &App) -> Option<String> {
        let upstream = self.changes(worktree, cx)?.upstream.as_ref()?;
        Some(format!("From {}", upstream.remote))
    }

    /// Checks out a branch in `worktree`, then reads the project's branches and themes again. Git
    /// refuses rather than overwrite uncommitted changes.
    pub fn check_out(
        &mut self,
        project: ProjectId,
        worktree: &Path,
        checkout: Checkout,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let title = match checkout {
            Checkout::Existing(_) => "Couldn't switch branch",
            Checkout::New(_) | Checkout::NewFrom { .. } | Checkout::Track { .. } => {
                "Couldn't create branch"
            }
        };
        // No control shows a refused checkout, so it toasts.
        let write = self.write(
            worktree,
            title.into(),
            Touches::Files,
            cx,
            move |git, worktree, trust| git.check_out(worktree, trust, &checkout),
        );
        cx.spawn(async move |this, cx| {
            let result = write.await;
            this.update(cx, |this, cx| {
                this.read_repository(project, cx).detach();
                this.read_themes(project, cx).detach();
            })?;
            result
        })
    }

    /// Adds a worktree at `folder` with a branch checked out, a new one starting where `worktree`
    /// is, then reads the project's worktrees and branches again, whether or not Git added it.
    /// Returns its path as the repository lists it, for showing it.
    pub fn add_worktree(
        &mut self,
        project: ProjectId,
        worktree: &Path,
        folder: PathBuf,
        checkout: Checkout,
        cx: &mut Context<Self>,
    ) -> Task<Result<PathBuf>> {
        let write = self.write(
            worktree,
            "Couldn't create worktree".into(),
            Touches::Files,
            cx,
            move |git, worktree, trust| git.add_worktree(worktree, trust, &folder, &checkout),
        );
        cx.spawn(async move |this, cx| {
            let added = write.await;
            let read = this.update(cx, |this, cx| this.read_repository(project, cx))?;
            read.await.ok();
            added
        })
    }

    /// Merges the local or remote branch `branch` into `worktree`'s. Stopping on conflicts isn't
    /// a failure: the changes then show the merge left to finish.
    pub fn merge(
        &mut self,
        worktree: &Path,
        branch: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<Merged>> {
        let project = self.project_at(worktree);
        let into = project.and_then(|project| self.branch(project, worktree));
        let about = into.map(|into| format!("Into {into}").into());
        let operation = Operation::Merge {
            worktree: worktree.to_path_buf(),
            branch: branch.clone(),
        };
        self.run(
            operation,
            about,
            |this, failure, cx| {
                this.write(
                    worktree,
                    failure,
                    Touches::Files,
                    cx,
                    move |git, worktree, trust| git.merge(worktree, trust, &branch),
                )
            },
            merge_says,
            cx,
        )
    }

    /// Puts `worktree` back as it was before the merge left to finish.
    pub fn abort_merge(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.write_work(worktree, GitWork::AbortMerge, cx, |git, worktree, trust| {
            git.abort_merge(worktree, trust)
        })
    }

    /// Sets aside every uncommitted change in `worktree`, untracked files too, as a stash named
    /// after its files, once the files at `unsaved` are saved, unless the changes say Tarkka doesn't
    /// offer one.
    pub fn stash(
        &mut self,
        worktree: &Path,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let changes = self.changes(worktree, cx);
        let offered = changes.is_none_or(|changes| changes.offers_stash());
        let mut files = changes.map_or(Vec::new(), |changes| changes.uncommitted.clone());
        for path in &unsaved {
            if files.iter().all(|file| file.path != *path) {
                files.push(FileChange::at(path.clone()));
            }
        }
        files.sort_by_cached_key(|file| list_order(&file.path));
        let message = stash_message(&files);
        self.save_then_work(
            |()| Says::Done,
            worktree,
            GitWork::Stash.about(Some(message.clone())),
            unsaved,
            cx,
            move |git, worktree, trust| {
                if !offered {
                    anyhow::bail!("Finish or abort the merge first");
                }
                git.stash(worktree, trust, &message)
            },
        )
    }

    pub fn drop_stash(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let work = GitWork::DropStash.about(self.stash_named(worktree, &sha, cx));
        self.write_work(worktree, work, cx, move |git, worktree, trust| {
            git.drop_stash(worktree, trust, &sha)
        })
    }

    pub(super) fn stash_named(&self, worktree: &Path, sha: &str, cx: &App) -> Option<SharedString> {
        let mut stashes = self.changes(worktree, cx)?.stashes.iter();
        let stash = stashes.find(|stash| stash.sha == sha)?;
        Some(stash.message.clone())
    }

    /// [`Self::write`] as `work`, which runs once at a time in `worktree` and reports how it
    /// went to every view. Work that talks to the remotes also waits for a background fetch,
    /// since Git fails one of two fetches that overlap when a remote branch moved.
    fn write_work<T: Send + 'static>(
        &mut self,
        worktree: &Path,
        work: impl Into<Described>,
        cx: &mut Context<Self>,
        git_work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        self.write_work_saying(|_| Says::Done, worktree, work, cx, git_work)
    }

    /// [`Self::write_work`] that Git can leave unfinished without failing, so what it says is up to
    /// its result.
    pub(super) fn write_work_saying<T: Send + 'static>(
        &mut self,
        says: impl FnOnce(&T) -> Says + 'static,
        worktree: &Path,
        work: impl Into<Described>,
        cx: &mut Context<Self>,
        git_work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        let Described { work, about } = work.into();
        let project = self.project_at(worktree).filter(|_| work.reaches_remote());
        let state = project.and_then(|project| self.project_states.get(&project));
        let fetching = state.and_then(|state| state.fetching.clone());
        self.run(
            Operation::git(worktree, work),
            about,
            |this, failure, cx| {
                let fetched = async move |_: &WeakEntity<Self>, _: &mut AsyncApp| {
                    if let Some(fetching) = fetching {
                        fetching.await;
                    }
                    Ok(())
                };
                this.write_after(fetched, worktree, failure, work.touches(), cx, git_work)
            },
            says,
            cx,
        )
    }

    /// [`Self::write_work_saying`] once the files at `unsaved` are [saved](Self::save_as_staged).
    /// When one can't be, Git does nothing.
    pub(super) fn save_then_work<T: Send + 'static>(
        &mut self,
        says: impl FnOnce(&T) -> Says + 'static,
        worktree: &Path,
        work: impl Into<Described>,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
        git_work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        let Described { work, about } = work.into();
        self.run(
            Operation::git(worktree, work),
            about,
            |this, failure, cx| {
                let saved = this.save_as_staged(worktree, unsaved, cx);
                this.write_after(saved, worktree, failure, work.touches(), cx, git_work)
            },
            says,
            cx,
        )
    }

    /// Runs `work` on `worktree` after every write before it, so a push sees the commit just
    /// made, then reads what it `touches` again whether or not Git accepted it. A failure is reported
    /// as `failure` says and returned.
    pub(super) fn write<T: Send + 'static>(
        &mut self,
        worktree: &Path,
        failure: Failure,
        touches: Touches,
        cx: &mut Context<Self>,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        self.write_after(async |_, _| Ok(()), worktree, failure, touches, cx, work)
    }

    /// [`Self::write`] that does `before` first, once its turn comes, and leaves out `work` when
    /// that fails.
    fn write_after<T: Send + 'static>(
        &mut self,
        before: impl AsyncFnOnce(&WeakEntity<Self>, &mut AsyncApp) -> Result<()> + 'static,
        worktree: &Path,
        failure: Failure,
        touches: Touches,
        cx: &mut Context<Self>,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        let (done, written) = oneshot::channel();
        let worktree = worktree.to_path_buf();
        self.writes.push(
            async move |this, cx| {
                let result = match before(&this, cx).await {
                    Ok(()) => Self::run_git(&this, &worktree, failure, work, cx).await,
                    Err(error) => Some(Err(error)),
                };
                let Some(result) = result else {
                    return;
                };
                let read = this.update(cx, |this, cx| {
                    this.read_after(worktree.clone(), touches, cx)
                });
                if let Ok(read) = read {
                    read.await.ok();
                }
                this.update(cx, |this, cx| this.follow_head(&worktree, cx))
                    .ok();
                done.send(result).ok();
            },
            cx,
        );
        cx.background_executor()
            .spawn(async move { written.await? })
    }

    /// Reads `worktree`'s changes again after a write there, and starts listing its files again if
    /// the write `touches` them. The task doesn't wait for the list.
    pub(super) fn read_after(
        &mut self,
        worktree: PathBuf,
        touches: Touches,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        if touches == Touches::Files {
            self.read_files(worktree.clone(), cx).detach();
        }
        self.read_changes(worktree, cx)
    }

    /// Runs a write whose turn it is, once no save is under way that could land on the files Git
    /// changes. `None` when Tarkka is closing.
    async fn run_git<T: Send + 'static>(
        this: &WeakEntity<Self>,
        worktree: &Path,
        failure: Failure,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Option<Result<T>> {
        let saves = this.update(cx, |this, cx| this.saves_under_way(worktree, cx));
        saves.ok()?.await;
        let write = this.update(cx, |this, cx| this.call_git(worktree, failure, work, cx));
        Some(write.ok()?.await)
    }

    /// Reads the project's worktrees again after a write in `worktree`, if that may have changed
    /// what its head is called: a detached head goes by its commit, and a rebase takes the branch
    /// away until it ends.
    fn follow_head(&mut self, worktree: &Path, cx: &mut Context<Self>) {
        let Some(project) = self.project_at(worktree) else {
            return;
        };
        let rebasing = (self.changes(worktree, cx)).is_some_and(|it| it.rebasing().is_some());
        if rebasing || self.branch(project, worktree).is_none() {
            self.read_repository(project, cx).detach();
        }
    }
}

/// Such as "2 commits to origin/main". The remote isn't known before the first push sets one up.
fn pushed(changes: &Changes) -> Option<String> {
    let commits = match changes.ahead_of_upstream() {
        0 => return None,
        1 => "1 commit".to_owned(),
        count => format!("{count} commits"),
    };
    Some(match &changes.upstream {
        Some(upstream) => format!("{commits} to {}", upstream.remote),
        None => commits,
    })
}

fn merge_says(merged: &Merged) -> Says {
    match merged {
        Merged::Done => Says::Done,
        Merged::UpToDate => Says::UpToDate,
        Merged::Conflicted => Says::Conflicted(None),
    }
}

fn moved_says(moved: &bool) -> Says {
    match moved {
        true => Says::Done,
        false => Says::UpToDate,
    }
}

/// The warning that staging everything left alone the conflicted files at `paths`, if there are
/// any.
pub fn skipped_conflicted(paths: &[PathBuf]) -> Option<Notice> {
    let title = match paths.len() {
        0 => return None,
        1 => "Skipped a conflicted file".into(),
        count => format!("Skipped {count} conflicted files").into(),
    };
    let names = paths.iter().filter_map(|path| path.file_name());
    let names = listed(names.map(|name| name.to_string_lossy()));
    Some(Notice {
        severity: Severity::Warning,
        origin: Origin::Git,
        title,
        detail: Some(format!("Left to settle: {names}").into()),
    })
}

pub(super) fn stash_message<'a>(files: impl IntoIterator<Item = &'a FileChange>) -> String {
    listed(files.into_iter().map(FileChange::name))
}

/// The first two `names`, and how many more there are.
pub(super) fn listed(names: impl Iterator<Item = impl AsRef<str>>) -> String {
    let names: Vec<_> = names.collect();
    let names: Vec<_> = names.iter().map(AsRef::as_ref).collect();
    match &names[..] {
        [first, second, more @ ..] if !more.is_empty() => {
            format!("{first}, {second} and {} more", more.len())
        }
        names => names.join(", "),
    }
}

#[cfg(test)]
mod tests;
