//! The pull requests a sample's remote has, whose commits [`FakeGit`] keeps once they're
//! downloaded.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context as _, Result, bail};

use super::{
    FakeGit, RefusedWrite, RemoteCall,
    worktree::{Recorded, Tree, line_counts, old_path, read, tree_changes},
};
use crate::{
    ChangedFile, CheckedOut, Commit, Comparison, FileChange, FileOrigin, FileSource, FileVersions,
    PullRequestCommits, Source, Trust,
    fixtures::{changes::AUTHOR, pull_requests::is_listed, reading},
};

#[derive(Debug)]
pub(super) struct Offered {
    commits: PullRequestCommits,
    base: Tree,
    head: Tree,
    downloaded: bool,
}

/// The folders held for a commit's files.
pub(super) type Apart = Arc<Mutex<HashSet<PathBuf>>>;

/// Lets go of a folder when it's dropped.
#[derive(Debug)]
struct Held {
    folder: PathBuf,
    apart: Apart,
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut apart = self.apart.lock().expect("not poisoned");
        apart.remove(&self.folder);
    }
}

impl FakeGit {
    /// Whether anything holds a folder [`check_out_apart`](crate::GitBackend::check_out_apart) gave
    /// out.
    pub fn holds_files_apart(&self) -> bool {
        !self.apart.lock().expect("not poisoned").is_empty()
    }

    /// Writes no files, as nothing that uses a fake reads them.
    pub(super) fn hold_apart(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        folder: &Path,
    ) -> Result<CheckedOut> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| {
            let known = state.known_commit(sha).map(|_| ());
            known.with_context(|| format!("bad object {sha}"))
        })?;
        let mut held = self.apart.lock().expect("not poisoned");
        let folder = (0..)
            .map(|number: usize| folder.join(number.to_string()))
            .find(|folder| !held.contains(folder))
            .expect("there's always another number");
        held.insert(folder.clone());
        Ok(CheckedOut {
            folder: folder.clone(),
            held: Box::new(Held {
                folder,
                apart: self.apart.clone(),
            }),
        })
    }

    /// Has every sample's remote give out `commits`, with the files each of them has. The pull
    /// request's branch starts at its base.
    pub fn offer(&self, commits: PullRequestCommits, base: Tree, head: Tree) {
        self.offered.lock().expect("not poisoned").push(Offered {
            commits,
            base,
            head,
            downloaded: false,
        });
    }

    /// One of the sample lists' pull requests changes the everyday files, unless others are
    /// [offered](Self::offer) for it.
    pub(super) fn compare(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &PullRequestCommits,
    ) -> Result<Comparison> {
        let mut offered = self.offered.lock().expect("not poisoned");
        let known = |it: &Offered| it.commits == *commits;
        if !offered.iter().any(known) && is_listed(commits) {
            let (base, head) = reading::everyday_trees();
            offered.push(Offered {
                commits: commits.clone(),
                base,
                head,
                downloaded: false,
            });
        }
        let found = offered.iter_mut().find(|it| known(it));
        if !found.as_ref().is_some_and(|it| it.downloaded) {
            trust.allow_write()?;
            self.reach_remote(RemoteCall::PullRequest);
            self.refuse_write(RefusedWrite::PullRequest, worktree)?;
        }
        let Some(offered) = found else {
            bail!("couldn't find remote ref {}", commits.head_ref);
        };
        offered.downloaded = true;
        let (base, head) = (&offered.base, &offered.head);
        let changed = tree_changes(base, head, true).into_iter();
        let versions = |file: &FileChange| (read(base, old_path(file)), read(head, &file.path));
        let files = changed.map(|(path, renamed_from, status)| {
            let mut file = FileChange {
                renamed_from,
                index: Some(status),
                ..FileChange::at(path)
            };
            let (old, new) = versions(&file);
            (file.added, file.removed) = line_counts(&old, &new);
            file
        });
        let files: Vec<_> = files.collect();
        let recorded = |sha: &str, title: &'static str, files: Vec<FileChange>| Recorded {
            commit: Commit {
                sha: sha.to_owned().into(),
                author: AUTHOR.into(),
                title: title.into(),
                description: None,
                pushed: true,
                merge: false,
            },
            versions: files.iter().map(versions).collect(),
            files,
        };
        let made = recorded(
            &commits.head,
            "Hold a boat until its train is in",
            files.clone(),
        );
        let start = recorded(&commits.base, "Print the timetable by pier", Vec::new());
        self.in_worktree(worktree, |state| {
            if state.known_commit(&commits.head).is_none() {
                state.pull_requests.push([made, start]);
            }
            Ok(())
        })?;
        Ok(Comparison {
            source: Source::Between {
                from: commits.base.clone().into(),
                to: commits.head.clone().into(),
            },
            files,
        })
    }

    /// Both versions of `file` between the commits `from` and `to`.
    pub(super) fn versions_between(
        &self,
        from: &str,
        to: &str,
        file: &ChangedFile,
    ) -> Result<FileVersions> {
        let offered = self.offered.lock().expect("not poisoned");
        let between = |it: &&Offered| it.commits.base == from && it.commits.head == to;
        let offered = offered.iter().find(between).filter(|it| it.downloaded);
        let offered = offered.with_context(|| format!("bad object {to}"))?;
        let source = |path: &Path, sha: &str| FileSource {
            path: path.to_path_buf(),
            origin: FileOrigin::Commit(Some(sha.to_owned())),
        };
        Ok(FileVersions {
            old: read(&offered.base, file.old_path()),
            new: read(&offered.head, &file.path),
            old_source: source(file.old_path(), from),
            new_source: source(&file.path, to),
        })
    }
}
