//! A worktree described by its commits, for a sample project that's kept in another crate.

use std::{mem, path::PathBuf};

use super::fake_git::{FakeWorktree, Tree};
use crate::{Base, Upstream};

/// A worktree on a branch of its own, which follows one on `origin`.
pub struct ProjectWorktree {
    /// The branch it started from.
    pub base: &'static str,
    /// That branch's commits, oldest first.
    pub earlier: Vec<ProjectCommit>,
    /// Its own since, oldest first.
    pub commits: Vec<ProjectCommit>,
    /// The files that aren't committed, as they are on disk.
    pub uncommitted: Tree,
    /// Which of those are staged.
    pub staged: Vec<PathBuf>,
}

/// A commit, and each file it changes as it has it.
pub struct ProjectCommit {
    pub sha: &'static str,
    pub title: String,
    pub files: Tree,
    pub pushed: bool,
}

impl ProjectWorktree {
    pub(super) fn state(self) -> FakeWorktree {
        let mut state = FakeWorktree::default();
        commit(&mut state, self.earlier);
        state.earlier = mem::take(&mut state.commits);
        state.base = Some(Base {
            branch: self.base.into(),
            named: false,
        });
        state.upstream = Some(Upstream {
            remote: "origin".into(),
            behind: 0,
        });
        commit(&mut state, self.commits);
        state.disk.extend(self.uncommitted);
        let staged = state.set_staged(&self.staged, true);
        staged.expect("they're on disk");
        state
    }
}

fn commit(state: &mut FakeWorktree, commits: Vec<ProjectCommit>) {
    for it in commits {
        state.disk.extend(it.files.clone());
        state.index.extend(it.files);
        let made = state.commit(it.sha.into(), &it.title);
        made.expect("it changes a file");
        state.commits[0].commit.pushed = it.pushed;
    }
}
