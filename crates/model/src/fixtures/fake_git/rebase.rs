//! A rebase as `FakeGit` runs it: a branch's commits made again on top of another branch, one at a
//! time, stopping at each that conflicts. A run of cherry-picks goes on the same way.

use std::{collections::VecDeque, mem, ops::Range, path::PathBuf};

use anyhow::{Result, bail};
use gpui::SharedString;

use super::{
    ConflictStages, FakeWorktree, Recorded, set,
    worktree::{Tree, read},
};
use crate::{
    ChangedLines, InProgress, LineDiff, Merged, Rebasing, Replayed, Upstream, Version,
    fixtures::BranchCommit, short_sha,
};

/// A branch and its upstream, each with commits the other lacks.
#[derive(Clone, Debug)]
pub(crate) struct Diverged {
    upstream: SharedString,
    /// The files as the upstream has them.
    files: Tree,
    commits: VecDeque<Replay>,
}

/// A commit to make again.
#[derive(Clone, Debug)]
pub(crate) struct Replay {
    pub sha: SharedString,
    pub message: SharedString,
    /// Each file it changes, before and after.
    pub changes: Vec<(PathBuf, Version, Version)>,
}

/// The branch before a rebase, which aborting it brings back.
#[derive(Clone, Debug, Default)]
pub(crate) struct BeforeRebase {
    pub files: Tree,
    pub commits: Vec<Recorded>,
    pub upstream: Option<Upstream>,
}

impl FakeWorktree {
    /// Leaves the worktree on a branch with `commits` that `upstream` lacks. The upstream has the
    /// files as they are here, and the branch started from them as they were before what's
    /// incoming split off.
    pub fn diverge(&mut self, upstream: &str, commits: Vec<BranchCommit>) {
        let files = self.head.clone();
        for file in self
            .incoming
            .take()
            .into_iter()
            .flat_map(|(_, files)| files)
        {
            let base = (file.base != Version::Missing).then_some(file.base);
            set(&mut self.head, &file.path, base);
        }
        self.commits.clear();
        let mut replays = VecDeque::new();
        for (number, commit) in commits.into_iter().enumerate() {
            let replay = Replay {
                sha: format!("5e7{number:04x}{:033}", 0).into(),
                message: commit.message.into(),
                changes: (commit.files.into_iter())
                    .map(|(path, after)| {
                        let path = PathBuf::from(path);
                        let before = read(&self.head, &path);
                        (path, before, Version::Text(after))
                    })
                    .collect(),
            };
            self.index = self.head.clone();
            for (path, _, after) in &replay.changes {
                set(&mut self.index, path, Some(after.clone()));
            }
            self.commit_replayed(replay.sha.clone(), &replay.message)
                .expect("it has a message");
            replays.push_back(replay);
        }
        self.disk = self.head.clone();
        self.upstream = Some(Upstream {
            remote: upstream.to_owned().into(),
            behind: 1,
        });
        self.diverged = Some(Diverged {
            upstream: upstream.to_owned().into(),
            files,
            commits: replays,
        });
    }

    /// Rebases the branch onto its upstream, as far as the first commit that conflicts. One that
    /// lacks nothing of it has nothing to do.
    pub fn rebase(&mut self) -> Result<Merged> {
        let before = self.before_rebase();
        let branch = self.head_sha();
        if let Some(upstream) = &mut self.upstream {
            upstream.behind = 0;
        }
        let Some(diverged) = self.diverged.clone() else {
            return Ok(Merged::Done);
        };
        let listed = diverged.commits.iter().map(|commit| Replayed {
            sha: short_sha(&commit.sha).to_owned().into(),
            title: commit
                .message
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned()
                .into(),
        });
        self.start_rebase(
            before,
            Rebasing {
                joins: [branch, diverged.upstream.clone()],
                onto: diverged.upstream,
                commits: listed.collect(),
                step: 0,
                message: "".into(),
                conflicted: Vec::new(),
            },
        );
        for tree in [&mut self.head, &mut self.index, &mut self.disk] {
            tree.clone_from(&diverged.files);
        }
        self.commits.clear();
        // HEAD is on no branch until the rebase ends.
        self.upstream = None;
        self.replaying = diverged.commits;
        self.replay_rest()
    }

    pub fn start_rebase(&mut self, before: BeforeRebase, rebasing: Rebasing) {
        self.before_rebase = Some(before);
        self.in_progress = Some(InProgress::Rebase(rebasing));
    }

    pub fn before_rebase(&self) -> BeforeRebase {
        BeforeRebase {
            files: self.head.clone(),
            commits: self.commits.clone(),
            upstream: self.upstream.clone(),
        }
    }

    /// Commits the commit that stopped as the index has it, and goes on to the rest.
    pub fn continue_rebase(&mut self) -> Result<Merged> {
        self.commit_stopped()?;
        self.replay_rest()
    }

    /// Commits the commit that stopped as the index has it, and leaves the rest.
    pub fn commit_stopped(&mut self) -> Result<()> {
        if let Some(InProgress::Rebase(rebasing)) = &self.in_progress {
            let sha = rebasing.stopped().map(|commit| commit.sha.clone());
            let message = rebasing.message.clone();
            self.commit_replayed(sha.unwrap_or_default(), &message)?;
        }
        self.settled.clear();
        Ok(())
    }

    pub fn replay_rest(&mut self) -> Result<Merged> {
        while let Some(next) = self.replaying.pop_front() {
            if let Some(InProgress::Rebase(rebasing)) = &mut self.in_progress {
                rebasing.step = rebasing.commits.len() - self.replaying.len();
                rebasing.message = next.message.clone();
            }
            self.settled.clear();
            let untracked = |path| self.disk.contains_key(path) && !self.index.contains_key(path);
            if next.changes.iter().any(|(path, ..)| untracked(path)) {
                if self.before_rebase.is_some() {
                    self.replaying.push_front(next);
                } else {
                    self.in_progress = None;
                    self.replaying.clear();
                }
                bail!("untracked working tree files would be overwritten by merge");
            }
            let copied = next.copied(!self.replaying.is_empty());
            self.copied = next.changes.iter().map(|it| it.0.clone()).collect();
            for (path, before, after) in next.changes {
                self.replay_file(path, before, after);
            }
            if !self.conflicts.is_empty() {
                if self.before_rebase.is_none() {
                    self.start_settling(copied);
                }
                return Ok(Merged::Conflicted);
            }
            self.commit_replayed(next.sha, &next.message)?;
        }
        if let Some(before) = self.before_rebase.take()
            && self.diverged.take().is_some()
        {
            self.upstream = before.upstream.map(|it| Upstream { behind: 0, ..it });
        }
        self.settled.clear();
        self.in_progress = None;
        Ok(Merged::Done)
    }

    /// The files changed by the commit that `rebasing` stopped on.
    pub fn changed_by(&self, rebasing: &Rebasing) -> impl Iterator<Item = &PathBuf> {
        let commits = self.diverged.iter().flat_map(|it| &it.commits);
        let stopped = commits.skip(rebasing.step.saturating_sub(1)).take(1);
        stopped.flat_map(|commit| commit.changes.iter().map(|(path, ..)| path))
    }

    fn replay_file(&mut self, path: PathBuf, base: Version, theirs: Version) {
        let ours = read(&self.head, &path);
        let (merged, conflicted) = match (&base, &ours, &theirs) {
            _ if ours == base => (theirs.clone(), false),
            (Version::Text(base), Version::Text(ours), Version::Text(theirs)) => {
                let (text, conflicted) = merged(base, ours, theirs);
                (Version::Text(text), conflicted)
            }
            (_, Version::Missing, _) => (theirs.clone(), true),
            _ => (ours, true),
        };
        let on_disk = (merged != Version::Missing).then(|| merged.clone());
        set(&mut self.disk, &path, on_disk.clone());
        if conflicted {
            let left = ConflictStages {
                base,
                theirs,
                on_disk: merged,
            };
            self.conflicts.insert(path, left);
        } else {
            set(&mut self.index, &path, on_disk);
        }
    }

    /// Commits the index as `sha`, which the samples keep for a commit made again. One that
    /// changes nothing by now is left out, as Git leaves it out.
    pub fn commit_replayed(&mut self, sha: SharedString, message: &str) -> Result<()> {
        if self.index != self.head {
            let recorded = self.record(&self.head, sha, message)?;
            self.commits.insert(0, recorded);
            self.head = self.index.clone();
        }
        Ok(())
    }

    /// Puts every file and commit back as the branch had it before the rebase, and ends it.
    pub fn abort_rebase(&mut self) {
        let before = self.before_rebase.take().unwrap_or_default();
        let tracked = [mem::take(&mut self.head), mem::take(&mut self.index)];
        for path in tracked.iter().flat_map(Tree::keys) {
            self.disk.remove(path);
        }
        self.disk.extend(before.files.clone());
        self.index = before.files.clone();
        self.head = before.files;
        self.commits = before.commits;
        self.upstream = before.upstream;
        self.conflicts.clear();
        self.settled.clear();
        self.replaying.clear();
        self.in_progress = None;
    }
}

/// `base` with what each side changed in it, as Git merges lines, and whether any of that
/// conflicts. Changes that touch do, unless both sides made the same one.
fn merged(base: &str, ours: &str, theirs: &str) -> (String, bool) {
    let sides = [ours, theirs].map(|side| (lines(side), LineDiff::new(base, side).changes));
    let base = lines(base);
    let changes = sides.iter().flat_map(|(_, changes)| changes);
    let mut changed: Vec<Range<usize>> = changes.map(|it| it.old.clone()).collect();
    changed.sort_by_key(|lines| (lines.start, lines.end));
    let mut hunks: Vec<Range<usize>> = Vec::new();
    for lines in changed {
        match hunks.last_mut() {
            Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
            _ => hunks.push(lines),
        }
    }

    let (mut text, mut conflicted, mut at) = (String::new(), false, 0);
    for hunk in hunks {
        text.extend(base[at..hunk.start].iter().copied());
        at = hunk.end;
        let was = base[hunk.clone()].concat();
        let [ours, theirs] = [&sides[0], &sides[1]]
            .map(|(lines, changes)| lines[lines_now(&hunk, changes)].concat());
        if ours == was || ours == theirs {
            text += &theirs;
        } else if theirs == was {
            text += &ours;
        } else {
            conflicted = true;
            text += &format!("<<<<<<< HEAD\n{ours}=======\n{theirs}>>>>>>> theirs\n");
        }
    }
    text.extend(base[at..].iter().copied());
    (text, conflicted)
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Where the old lines in `hunk` are after `changes`, each of which is all in it or outside it.
fn lines_now(hunk: &Range<usize>, changes: &[ChangedLines]) -> Range<usize> {
    let moved = |to: usize, before: &dyn Fn(&ChangedLines) -> bool| {
        let before = changes.iter().filter(|it| before(it));
        let (added, removed) = before.fold((0, 0), |(added, removed), it| {
            (added + it.new.len(), removed + it.old.len())
        });
        to + added - removed
    };
    moved(hunk.start, &|it| it.old.end < hunk.start)..moved(hunk.end, &|it| {
        it.old.start <= hunk.end
    })
}
