//! Git commands that change a repository, one at a time, each followed by a read of the changes.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use futures::{FutureExt as _, channel::oneshot, future::Shared};
use gpui::{AppContext as _, Context, SharedString, Task};

use super::{GitWork, Operation, ProjectId, Projects, Trust, WorktreeState};
use crate::{
    Changes, Checkout, ConflictSide, Failure, FileChange, GitBackend, Load, Merged, Notice, Origin,
    Prompts, Reconcile, Restore, Restored, Rope, Severity, Version, conflict::has_markers,
};

/// How long a fetch in the background waits after the last one.
const BACKGROUND_FETCH_EVERY: Duration = Duration::from_secs(5 * 60);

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
    /// Staging is how Git records a conflict as settled, so a conflicted file is read first, and
    /// one that still has markers on disk is left alone. Returns the path of each file left alone.
    /// Only [`Self::mark_resolved`] stages one as it is.
    pub fn set_staged(
        &mut self,
        worktree: &Path,
        path: &Path,
        staged: bool,
        cx: &mut Context<Self>,
    ) -> Task<Vec<PathBuf>> {
        self.stage_settled(worktree, vec![path.to_path_buf()], staged, cx)
    }

    /// [`Self::set_staged`] for every uncommitted file but the ones a merge stopped on, whose
    /// conflicts are settled one by one. Returns those still conflicted with the ones left alone.
    /// Unstaging leaves out what the merge brought in too, which its commit needs.
    pub fn set_all_staged(
        &mut self,
        worktree: &Path,
        staged: bool,
        cx: &mut Context<Self>,
    ) -> Task<Vec<PathBuf>> {
        let Some(changes) = self.changes(worktree, cx) else {
            return Task::ready(Vec::new());
        };
        let files = changes.uncommitted.iter();
        let (stopped_on, others): (Vec<_>, Vec<_>) = files
            .filter(|file| staged || !file.merged_in)
            .partition(|file| changes.merge_stopped_on(&file.path));
        let others = others.iter().map(|file| file.path.clone()).collect();
        let conflicted = stopped_on
            .iter()
            .filter(|file| staged && file.is_conflicted());
        let conflicted: Vec<_> = conflicted.map(|file| file.path.clone()).collect();
        let left = self.stage_settled(worktree, others, staged, cx);
        cx.background_spawn(async move { [conflicted, left.await].concat() })
    }

    /// Stages the conflicted file at `path` whatever is in it, which records its conflicts as
    /// settled. The caller has checked it for markers.
    pub fn mark_resolved(&mut self, worktree: &Path, path: &Path, cx: &mut Context<Self>) {
        self.write_staging(worktree, &[path.to_path_buf()], true, cx);
    }

    /// Stages `paths` but for the conflicted files among them that still have markers on disk,
    /// which it returns, or unstages them all. A conflicted file that can't be read is reported
    /// and not staged.
    fn stage_settled(
        &mut self,
        worktree: &Path,
        paths: Vec<PathBuf>,
        staged: bool,
        cx: &mut Context<Self>,
    ) -> Task<Vec<PathBuf>> {
        let changes = self.changes(worktree, cx);
        let (conflicted, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| {
            let file = changes.and_then(|changes| changes.file(path));
            staged && file.is_some_and(FileChange::is_conflicted)
        });
        if !others.is_empty() {
            self.write_staging(worktree, &others, staged, cx);
        }
        if conflicted.is_empty() {
            return Task::ready(Vec::new());
        }
        let read = self.call_git(
            worktree,
            "Couldn't stage",
            move |git, worktree, _| {
                let (mut marked, mut settled) = (Vec::new(), Vec::new());
                for path in conflicted {
                    match git.read_file(worktree, &path)? {
                        Version::Text(text) if has_markers(&Rope::from_str(&text)) => {
                            marked.push(path)
                        }
                        _ => settled.push(path),
                    }
                }
                Ok((marked, settled))
            },
            cx,
        );
        let worktree = worktree.to_path_buf();
        let (done, left) = oneshot::channel();
        // Detached, so a caller that lets go of the answer still stages the settled ones.
        cx.spawn(async move |this, cx| {
            let Ok((marked, settled)) = read.await else {
                return;
            };
            if !settled.is_empty() {
                this.update(cx, |this, cx| {
                    this.write_staging(&worktree, &settled, true, cx)
                })
                .ok();
            }
            done.send(marked).ok();
        })
        .detach();
        cx.background_executor()
            .spawn(async move { left.await.unwrap_or_default() })
    }

    /// Settles the conflicted file at `path` by deleting it, for one that a side deleted.
    pub fn resolve_by_deleting(&mut self, worktree: &Path, path: &Path, cx: &mut Context<Self>) {
        let deleted = path.to_path_buf();
        self.write_index(
            worktree,
            format!("Couldn't delete {}", path.display()),
            |changes| changes.delete_file(path),
            move |git, worktree, trust| git.delete_file(worktree, trust, &deleted),
            cx,
        );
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
            |changes| changes.set_staged_paths(&[path.to_path_buf()], true),
            move |git, worktree, trust| git.take_side(worktree, trust, &taken, side),
            cx,
        );
    }

    /// Makes the file at `path` conflicted again after it was settled, in a merge that's left to
    /// finish. It stays as it is on disk, or goes back to what it `had` before it was settled.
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

    /// Puts the file at `path` back as the merge left it, conflicted, over what's on disk now. The
    /// task ends once the changes are read again.
    pub fn restart_conflict(
        &mut self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let title = format!("Couldn't start {} over", path.display());
        let path = path.to_path_buf();
        self.write(worktree, title.into(), cx, move |git, worktree, trust| {
            git.restart_conflict(worktree, trust, &path)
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
            |changes| changes.set_staged_paths(paths, staged),
            move |git, worktree, trust| git.set_staged(worktree, trust, &pathspecs, staged),
            cx,
        );
    }

    /// Shows a change to Git's index in the cached changes with `show`, then makes it with
    /// `write`, after any write before it, and reads the changes again. Nothing is written before
    /// the changes are first read.
    fn write_index(
        &mut self,
        worktree: &Path,
        failure: impl Into<Failure>,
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
                let Ok(write) =
                    this.update(cx, |this, cx| this.call_git(&worktree, failure, write, cx))
                else {
                    return;
                };
                // The backend reports a write Git refused. The read shows what Git has either way.
                write.await.ok();
                let read = this.update(cx, |this, cx| {
                    state.update(cx, |state, _| state.unwritten -= 1).ok();
                    this.read_changes(worktree, cx)
                });
                if let Ok(read) = read {
                    read.await.ok();
                }
            },
            cx,
        );
    }

    /// Deletes the file at `path` from `worktree`'s disk and index, as `git rm` does, which
    /// resolves a conflict left in it. Edits no commit has go with it.
    pub fn delete_file(
        &mut self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let title = format!("Couldn't delete {}", path.display());
        let path = path.to_path_buf();
        self.write(worktree, title.into(), cx, move |git, worktree, trust| {
            git.delete_file(worktree, trust, &path)
        })
    }

    /// Commits what's staged in `worktree` with `message`. A failure, such as nothing staged, is
    /// reported and returned. A second commit while one runs is refused, so its message is never
    /// taken for the first's.
    pub fn commit(
        &mut self,
        worktree: &Path,
        message: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.write_work(
            worktree,
            GitWork::Commit,
            cx,
            move |git, worktree, trust| git.commit(worktree, trust, &message),
        )
    }

    /// Downloads what `worktree`'s remotes have, so its changes and its project's branches say
    /// how far behind they are. Git may ask for a password.
    pub fn fetch(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        let project = self.project_at(worktree);
        let fetch = self.write_work(worktree, GitWork::Fetch, cx, |git, worktree, trust| {
            git.fetch(worktree, trust, Prompts::Allowed)
        });
        cx.spawn(async move |this, cx| {
            let moved = fetch.await?;
            let Some(project) = project else {
                return Ok(());
            };
            let read = this.update(cx, |this, cx| {
                this.note_fetched(project);
                moved.then(|| this.read_repository(project, cx))
            })?;
            if let Some(read) = read {
                read.await.ok();
            }
            Ok(())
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

    /// Says `project` was last fetched at `at`.
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn insert_fetched(&mut self, project: ProjectId, at: SystemTime) {
        self.project_state_mut(project).fetch_finished = Some(at);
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

    /// Moves `worktree`'s branch up to its upstream, refusing to merge or rebase.
    pub fn pull(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.write_work(worktree, GitWork::Pull, cx, |git, worktree, trust| {
            git.pull(worktree, trust)
        })
    }

    /// Brings an upstream `worktree`'s branch has diverged from into it, by a merge or a rebase.
    /// Stopping on conflicts isn't a failure, and the changes then show what's left to finish. A
    /// rebase that does is posted as a warning. A merge is the caller's to show.
    pub fn pull_with(
        &mut self,
        worktree: &Path,
        how: Reconcile,
        cx: &mut Context<Self>,
    ) -> Task<Result<Merged>> {
        let stopped = move |merged: &Merged| {
            (how == Reconcile::Rebase && *merged == Merged::Conflicted).then(rebase_stopped)
        };
        self.write_work_saying(
            worktree,
            GitWork::Pull,
            stopped,
            cx,
            move |git, at, trust| git.pull_with(at, trust, how),
        )
    }

    /// Goes on with the rebase left to finish in `worktree`. Stopping again on the next commit
    /// that conflicts isn't a failure, and is posted as a warning.
    pub fn continue_rebase(
        &mut self,
        worktree: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<Merged>> {
        let stopped = |merged: &Merged| (*merged == Merged::Conflicted).then(rebase_stopped);
        let work = GitWork::ContinueRebase;
        self.write_work_saying(worktree, work, stopped, cx, |git, worktree, trust| {
            git.continue_rebase(worktree, trust)
        })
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

    /// Sends `worktree`'s commits to its upstream, setting one up when there's none.
    pub fn push(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.write_work(worktree, GitWork::Push, cx, |git, worktree, trust| {
            git.push(worktree, trust)
        })
    }

    /// Checks out a branch in `worktree`, then reads the project's branches and themes and the
    /// worktree's files again. Git refuses rather than overwrite uncommitted changes.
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
        let write = self.write(worktree, title.into(), cx, move |git, worktree, trust| {
            git.check_out(worktree, trust, &checkout)
        });
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let result = write.await;
            this.update(cx, |this, cx| {
                this.read_repository(project, cx).detach();
                this.read_themes(project, cx).detach();
                this.read_files(worktree, cx).detach();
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
        self.write(
            worktree,
            "Couldn't merge".into(),
            cx,
            move |git, worktree, trust| git.merge(worktree, trust, &branch),
        )
    }

    /// Puts `worktree` back as it was before the merge left to finish.
    pub fn abort_merge(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.write_work(worktree, GitWork::AbortMerge, cx, |git, worktree, trust| {
            git.abort_merge(worktree, trust)
        })
    }

    /// Sets aside every uncommitted change in `worktree`, untracked files too, as a stash named
    /// after its files, unless the changes say Tarkka doesn't offer one.
    pub fn stash(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        let changes = self.changes(worktree, cx);
        let offered = changes.is_none_or(|changes| changes.offers_stash());
        let files = changes.map(|changes| &changes.uncommitted[..]);
        let message = stash_message(files.unwrap_or_default());
        self.write_work(worktree, GitWork::Stash, cx, move |git, worktree, trust| {
            if !offered {
                anyhow::bail!("Finish or abort the merge first");
            }
            git.stash(worktree, trust, &message)
        })
    }

    /// Brings back the stash at `sha` into `worktree`, dropping it once it's back unless
    /// `restore` keeps it or it conflicts, which is posted as a warning.
    pub fn restore_stash(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        restore: Restore,
        cx: &mut Context<Self>,
    ) -> Task<Result<Restored>> {
        let work = match restore {
            Restore::Pop => GitWork::PopStash,
            Restore::Apply => GitWork::ApplyStash,
        };
        self.run(
            Operation::git(worktree, work),
            |this, failure, cx| {
                this.write(worktree, failure, cx, move |git, worktree, trust| {
                    git.restore_stash(worktree, trust, &sha, restore)
                })
            },
            move |restored| (*restored == Restored::Conflicted).then(|| stash_conflicted(restore)),
            cx,
        )
    }

    /// Deletes the stash at `sha` without bringing it back.
    pub fn drop_stash(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.write_work(
            worktree,
            GitWork::DropStash,
            cx,
            move |git, worktree, trust| git.drop_stash(worktree, trust, &sha),
        )
    }

    /// [`Self::write`] as `work`, which runs once at a time in `worktree` and reports how it
    /// went to every view. Work that talks to the remotes also waits for a background fetch,
    /// since Git fails one of two fetches that overlap when a remote branch moved.
    fn write_work<T: Send + 'static>(
        &mut self,
        worktree: &Path,
        work: GitWork,
        cx: &mut Context<Self>,
        git_work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        self.write_work_saying(worktree, work, |_| None, cx, git_work)
    }

    /// [`Self::write_work`], posting what `said` gives for the result in place of the work's own
    /// word for done.
    fn write_work_saying<T: Send + 'static>(
        &mut self,
        worktree: &Path,
        work: GitWork,
        said: impl FnOnce(&T) -> Option<Notice> + 'static,
        cx: &mut Context<Self>,
        git_work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        let project = self.project_at(worktree).filter(|_| work.reaches_remote());
        let state = project.and_then(|project| self.project_states.get(&project));
        let fetching = state.and_then(|state| state.fetching.clone());
        self.run(
            Operation::git(worktree, work),
            |this, failure, cx| this.write_after(fetching, worktree, failure, cx, git_work),
            said,
            cx,
        )
    }

    /// Runs `work` on `worktree` after every write before it, so a push sees the commit just
    /// made, then reads the changes again whether or not Git accepted it. A failure is reported as
    /// `failure` says and returned.
    pub(super) fn write<T: Send + 'static>(
        &mut self,
        worktree: &Path,
        failure: Failure,
        cx: &mut Context<Self>,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        self.write_after(None, worktree, failure, cx, work)
    }

    /// [`Self::write`], starting once `after` ends too.
    fn write_after<T: Send + 'static>(
        &mut self,
        after: Option<Shared<Task<bool>>>,
        worktree: &Path,
        failure: Failure,
        cx: &mut Context<Self>,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
    ) -> Task<Result<T>> {
        let (done, written) = oneshot::channel();
        let worktree = worktree.to_path_buf();
        self.writes.push(
            async move |this, cx| {
                if let Some(after) = after {
                    after.await;
                }
                let Ok(write) =
                    this.update(cx, |this, cx| this.call_git(&worktree, failure, work, cx))
                else {
                    return;
                };
                let result = write.await;
                let read = this.update(cx, |this, cx| this.read_changes(worktree.clone(), cx));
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

/// The warning that a rebase stopped on conflicts, with the rest of it left to do.
fn rebase_stopped() -> Notice {
    Notice {
        severity: Severity::Warning,
        origin: Origin::Git,
        title: "Rebase stopped on conflicts".into(),
        detail: Some("Settle each file's conflicts, then continue".into()),
    }
}

/// The warning that a stash came back with conflicts to resolve, and was kept.
pub fn stash_conflicted(restore: Restore) -> Notice {
    let title = match restore {
        Restore::Pop => "Popped with conflicts",
        Restore::Apply => "Applied with conflicts",
    };
    Notice {
        severity: Severity::Warning,
        origin: Origin::Git,
        title: title.into(),
        detail: Some("Resolve them, then drop the stash. It was kept.".into()),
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

/// The names of the first two `files`, and how many more there are.
pub(super) fn stash_message<'a>(files: impl IntoIterator<Item = &'a FileChange>) -> String {
    listed(files.into_iter().map(FileChange::name))
}

/// The first two `names`, and how many more there are.
fn listed(names: impl Iterator<Item = impl AsRef<str>>) -> String {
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
