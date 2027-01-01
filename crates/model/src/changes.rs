//! A worktree's uncommitted files and its branch's commits, with how far it is from its upstream
//! and the work its repository has stashed.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui::SharedString;

/// How a file changed, as Git's status letters say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    /// Moved from the path in [`FileChange::renamed_from`], perhaps with edits.
    Renamed,
    /// New and not yet added. Only the worktree side can be untracked.
    Untracked,
    /// Left mid-merge with conflicts to resolve.
    Conflicted,
}

/// How much of a file's change the next commit takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staging {
    Unstaged,
    /// Some hunks are staged and some aren't, as when Git reports a file as `MM`.
    Partly,
    Staged,
}

#[derive(Clone, Debug)]
pub struct FileChange {
    /// Relative to the worktree's root.
    pub path: PathBuf,
    /// Where a renamed file came from.
    pub renamed_from: Option<PathBuf>,
    /// The staged part: what the index changes against HEAD, if anything.
    pub index: Option<FileStatus>,
    /// The unstaged part: what the worktree changes against the index, if anything.
    pub worktree: Option<FileStatus>,
    pub added: usize,
    pub removed: usize,
    /// What brought it in without a conflict: the merge left to finish, or a rebase, in the commit
    /// it stopped on.
    pub merged_in: Option<Joining>,
}

impl FileChange {
    /// A file at `path` with nothing changed yet.
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            renamed_from: None,
            index: None,
            worktree: None,
            added: 0,
            removed: 0,
            merged_in: None,
        }
    }

    pub fn name(&self) -> SharedString {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned().into())
            .unwrap_or_default()
    }

    /// The folder it's in, relative to the root, or an empty string at the root.
    pub fn folder(&self) -> SharedString {
        self.path
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned().into())
            .unwrap_or_default()
    }

    /// The status to show: a conflict first, then the staged side, then the unstaged one.
    pub fn status(&self) -> FileStatus {
        if self.worktree == Some(FileStatus::Conflicted) {
            return FileStatus::Conflicted;
        }
        self.index.or(self.worktree).unwrap_or(FileStatus::Modified)
    }

    /// Whether it's there on disk, rather than deleted. `None` for a conflicted file, whose status
    /// is the same when both sides deleted it.
    pub fn is_on_disk(&self) -> Option<bool> {
        let status = self.worktree.or(self.index);
        (!self.is_conflicted()).then_some(status != Some(FileStatus::Deleted))
    }

    /// Whether no commit has it, so discarding its changes deletes it.
    pub fn is_new(&self) -> bool {
        matches!(self.status(), FileStatus::Added | FileStatus::Untracked)
    }

    pub fn is_conflicted(&self) -> bool {
        self.status() == FileStatus::Conflicted
    }

    pub fn staging(&self) -> Staging {
        match (self.index, self.worktree) {
            (Some(_), None) => Staging::Staged,
            (Some(_), Some(_)) => Staging::Partly,
            (None, _) => Staging::Unstaged,
        }
    }

    /// Whether the commit left to make takes all of it as Git merged it. Unstaged, a merge would
    /// still join the two branches, but without what the other one did to this file, and a rebase
    /// wouldn't go on.
    pub fn is_held(&self) -> bool {
        self.merged_in.is_some() && self.staging() == Staging::Staged
    }

    /// Moves the whole change into the index, or all of it back out. Either resolves a conflict,
    /// as Git's add and reset do.
    fn set_staged(&mut self, staged: bool) {
        let status = match self.status() {
            FileStatus::Conflicted => FileStatus::Modified,
            status => status,
        };
        if staged {
            self.index = Some(match status {
                FileStatus::Untracked => FileStatus::Added,
                status => status,
            });
            self.worktree = None;
        } else {
            self.worktree = Some(match status {
                FileStatus::Added => FileStatus::Untracked,
                status => status,
            });
            self.index = None;
        }
    }
}

/// What Git sorts files by: their paths' bytes, so `a.rs` comes before `a/b.rs`.
pub fn git_order(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

/// What sorts files the way they're listed and read: a folder's own files first, by name, then the
/// folders in it, so the files in a folder are never apart.
pub fn list_order(path: &Path) -> impl Ord + use<> {
    let mut parts: Vec<_> = path
        .iter()
        .map(|part| (true, part.to_string_lossy().to_lowercase(), part.to_owned()))
        .collect();
    if let Some((is_folder, ..)) = parts.last_mut() {
        *is_folder = false;
    }
    parts
}

/// Which list a file is in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Uncommitted,
    Commit(SharedString),
    /// What the commit `to` has against `from`, such as a pull request's. Both are in full.
    Between {
        from: SharedString,
        to: SharedString,
    },
}

impl Source {
    /// The commit its new text is in. `None` for uncommitted files, which are on disk.
    pub fn commit(&self) -> Option<&SharedString> {
        match self {
            Source::Uncommitted => None,
            Source::Commit(sha) | Source::Between { to: sha, .. } => Some(sha),
        }
    }
}

/// A file in one of a worktree's lists, by its path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileKey {
    pub source: Source,
    pub path: PathBuf,
}

/// A commit as it's listed. What it changes is read once it's opened, with
/// [`Projects::read_commit`](crate::Projects::read_commit), since reading that for each one listed
/// takes far longer than listing them.
#[derive(Clone, Debug)]
pub struct Commit {
    /// In full, since a short one can become ambiguous.
    pub sha: SharedString,
    /// The name of who wrote it.
    pub author: SharedString,
    pub title: SharedString,
    pub description: Option<SharedString>,
    /// Whether the upstream has it.
    pub pushed: bool,
    /// Whether it's a merge, with more than one commit before it.
    pub merge: bool,
}

impl Commit {
    /// Its title, then its description under a blank line.
    pub fn message(&self) -> String {
        match &self.description {
            Some(description) => format!("{}\n\n{description}", self.title),
            None => self.title.to_string(),
        }
    }
}

/// How a commit's `sha` shows.
pub fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// Uncommitted work set aside with `git stash`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    pub sha: SharedString,
    /// The branch it was made on, or none when no branch was checked out or Git didn't say, as
    /// for an autostash.
    pub branch: Option<SharedString>,
    /// The message it was made with, or else the commit it was made on, or for a stash Git made
    /// itself, such as an autostash, what Git called it.
    pub message: SharedString,
    pub made: SystemTime,
}

/// The branch this one started from.
#[derive(Clone, Debug)]
pub struct Base {
    pub branch: SharedString,
    /// Whether the project named it, rather than Tarkka guessing it.
    pub named: bool,
}

/// Something Git stopped partway through, which finishing it or an abort ends, or whose conflicts are
/// all that's left of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InProgress {
    Merge(Merging),
    Rebase(Rebasing),
    Settling(Settling),
}

/// A way Git brings changes in from elsewhere, which ends in a commit here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joining {
    Merge,
    Rebase,
    CherryPick,
}

impl Joining {
    /// What it's called, as in "Abort merge".
    pub fn name(self) -> &'static str {
        match self {
            Joining::Merge => "merge",
            Joining::Rebase => "rebase",
            Joining::CherryPick => "cherry-pick",
        }
    }
}

/// Tells one time Git stopped from the next, however much of it is settled. A merge stops once and
/// a rebase at each commit that conflicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Merge([SharedString; 2]),
    Rebase {
        joins: [SharedString; 2],
        step: usize,
    },
    Settling(Option<SharedString>),
}

impl Stopped {
    /// Whether it's the same rebase as `earlier`, at a later commit.
    pub fn goes_on_from(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (
                Self::Rebase { joins, step },
                Self::Rebase {
                    joins: had,
                    step: at,
                },
            ) => joins == had && step > at,
            _ => false,
        }
    }
}

impl InProgress {
    fn stopped(&self) -> Stopped {
        match self {
            InProgress::Merge(merging) => Stopped::Merge(merging.joins.clone()),
            InProgress::Rebase(rebasing) => Stopped::Rebase {
                joins: rebasing.joins.clone(),
                step: rebasing.step,
            },
            InProgress::Settling(settling) => {
                let copied = match &settling.left_by {
                    LeftBy::CherryPick(copying) => Some(&copying.picked.sha),
                    _ => None,
                };
                Stopped::Settling(settling.merged.as_ref().or(copied).cloned())
            }
        }
    }

    /// `None` when Git has nothing to finish.
    pub fn joining(&self) -> Option<Joining> {
        match self {
            InProgress::Merge(_) => Some(Joining::Merge),
            InProgress::Rebase(_) => Some(Joining::Rebase),
            InProgress::Settling(settling) => match settling.left_by {
                LeftBy::CherryPick(_) => Some(Joining::CherryPick),
                _ => None,
            },
        }
    }

    /// Every file it stopped on, settled or not.
    pub fn conflicted(&self) -> &[PathBuf] {
        match self {
            InProgress::Merge(merging) => &merging.conflicted,
            InProgress::Rebase(rebasing) => &rebasing.conflicted,
            InProgress::Settling(settling) => &settling.conflicted,
        }
    }

    pub(crate) fn conflicted_mut(&mut self) -> &mut Vec<PathBuf> {
        match self {
            InProgress::Merge(merging) => &mut merging.conflicted,
            InProgress::Rebase(rebasing) => &mut rebasing.conflicted,
            InProgress::Settling(settling) => &mut settling.conflicted,
        }
    }

    /// Where each side of a conflict it left comes from, ours then theirs. Ours is the worktree's
    /// `branch`, or HEAD when it's on none. A rebase makes the user's own commits again on top of a
    /// branch, so there ours is that branch and theirs the commit.
    pub fn sides(&self, branch: Option<&SharedString>) -> [SharedString; 2] {
        let here = || branch.cloned().unwrap_or_else(|| "HEAD".into());
        match self {
            InProgress::Merge(merging) => [here(), merging.from.clone()],
            InProgress::Rebase(rebasing) => [rebasing.onto.clone(), "your commit".into()],
            InProgress::Settling(settling) => {
                let theirs = match &settling.left_by {
                    LeftBy::Stash => "your stash".into(),
                    LeftBy::CherryPick(copying) => copying.picked.sha.clone(),
                    LeftBy::Revert(undone) => format!("parent of {}", undone.sha).into(),
                    LeftBy::Unknown => "other changes".into(),
                };
                [here(), theirs]
            }
        }
    }
}

/// A merge Git stopped partway through, which a commit finishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merging {
    /// The SHAs of the branch's commit and the one merged into it.
    pub joins: [SharedString; 2],
    /// What's being merged in, as Git's message names it.
    pub from: SharedString,
    /// Git's message for the merge commit.
    pub message: SharedString,
    /// Every file it stopped on, settled or not, in [`list_order`] once they're read. A settled one
    /// that ends up as the branch had it isn't among the uncommitted files.
    pub conflicted: Vec<PathBuf>,
}

/// A rebase Git stopped partway through, on a commit that conflicts with what it's rebased
/// onto. Continuing commits that one as resolved and goes on to the next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rebasing {
    /// The SHAs of the branch's commit from before the rebase and the one it's rebased onto.
    pub joins: [SharedString; 2],
    /// What the branch's commits are being put on top of: a branch's name, or a short SHA when
    /// no branch is there.
    pub onto: SharedString,
    /// The branch's commits, in the order the rebase puts them there.
    pub commits: Vec<Replayed>,
    /// How many of `commits` it got to, the one that stopped included.
    pub step: usize,
    /// The message of the commit that stopped, which continuing keeps.
    pub message: SharedString,
    /// Every file that commit stopped on, settled or not, as in [`Merging::conflicted`].
    pub conflicted: Vec<PathBuf>,
}

impl Rebasing {
    /// The commit that stopped, which Git calls theirs. A rebase someone edited by hand can stop
    /// before its first commit.
    pub fn stopped(&self) -> Option<&Replayed> {
        self.commits.get(self.step.checked_sub(1)?)
    }

    /// Where that is among them, as in "Commit 1 of 3".
    pub fn place(&self) -> String {
        format!("Commit {} of {}", self.step, self.commits.len())
    }

    /// Whether no commit comes after the one that stopped.
    pub fn is_last(&self) -> bool {
        self.step >= self.commits.len()
    }
}

/// A commit a rebase makes again on top of another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replayed {
    /// Its short SHA on the branch.
    pub sha: SharedString,
    pub title: SharedString,
}

/// Conflicts left by something other than a merge or a rebase, such as bringing back a stash. It ends
/// when it's ended, or with the next commit. A cherry-pick only ends with its commit, and can wait
/// for that with no conflict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settling {
    pub left_by: LeftBy,
    /// The tree Git wrote for what it merged, which tells this from the next one to conflict. Some
    /// of Git's merge strategies write none.
    pub merged: Option<SharedString>,
    /// Every file that conflicted, settled or not, as in [`Merging::conflicted`].
    pub conflicted: Vec<PathBuf>,
}

/// What left the conflicts being settled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftBy {
    /// A stash that was popped or applied.
    Stash,
    /// A commit being copied here, or undone, by another program or, for a revert, by Tarkka.
    CherryPick(Copying),
    Revert(Picked),
    /// Settling the last file ends these.
    Unknown,
}

/// A commit that a cherry-pick stopped on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copying {
    pub picked: Picked,
    /// Whether Git goes on to another after it, in a run of several.
    pub more_follow: bool,
    /// Whether it changed nothing where it was made, and is copied for its message.
    pub was_empty: bool,
}

/// A commit that Git stopped on while it copied or undid it. The next commit is that copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    /// Shortened.
    pub sha: SharedString,
    /// Git's message for the copy.
    pub message: SharedString,
}

/// The remote branch this one tracks.
#[derive(Clone, Debug)]
pub struct Upstream {
    pub remote: SharedString,
    /// Commits the upstream has that this branch doesn't.
    pub behind: usize,
}

/// One worktree's changes, cached so that reading them never runs Git.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub base: Option<Base>,
    /// The base branch the project names, when the repository has no branch by that name, so
    /// `base` is a guess instead.
    pub unknown_base: Option<SharedString>,
    pub upstream: Option<Upstream>,
    /// The commit that's checked out, which `earlier` leaves out if it's a hidden merge.
    pub head: Option<SharedString>,
    pub uncommitted: Vec<FileChange>,
    /// The branch's own commits since its base, newest first.
    pub commits: Vec<Commit>,
    /// Whether the branch has more of its own than `commits` lists.
    pub cut_off: bool,
    /// The base's commits from where the branch started, newest first, as many as were asked
    /// for. None when the branch is cut off before it gets there.
    pub earlier: Vec<Commit>,
    /// What Git stopped partway through, if anything.
    pub in_progress: Option<InProgress>,
    /// Every stash in the repository, newest first, since its worktrees share them.
    pub stashes: Vec<Stash>,
}

impl Changes {
    pub fn ahead_of_base(&self) -> usize {
        self.commits.len()
    }

    pub fn ahead_of_upstream(&self) -> usize {
        self.commits.iter().filter(|commit| !commit.pushed).count()
    }

    pub fn conflicted_count(&self) -> usize {
        let uncommitted = self.uncommitted.iter();
        uncommitted.filter(|file| file.is_conflicted()).count()
    }

    pub fn merging(&self) -> Option<&Merging> {
        match &self.in_progress {
            Some(InProgress::Merge(merging)) => Some(merging),
            _ => None,
        }
    }

    /// The merge, the rebase or the cherry-pick that Git has left to finish.
    pub fn unfinished(&self) -> Option<Joining> {
        self.in_progress.as_ref()?.joining()
    }

    /// Where Git stopped in what's in progress.
    pub fn stopped(&self) -> Option<Stopped> {
        self.in_progress.as_ref().map(InProgress::stopped)
    }

    /// What Git is copying or undoing here, which it won't switch or merge in the middle of.
    pub fn picked(&self) -> Option<&Picked> {
        match self.in_progress.as_ref()? {
            InProgress::Settling(settling) => match &settling.left_by {
                LeftBy::CherryPick(copying) => Some(&copying.picked),
                LeftBy::Revert(picked) => Some(picked),
                LeftBy::Stash | LeftBy::Unknown => None,
            },
            _ => None,
        }
    }

    /// The commit a cherry-pick stopped on.
    pub fn copying(&self) -> Option<&Copying> {
        match self.in_progress.as_ref()? {
            InProgress::Settling(Settling {
                left_by: LeftBy::CherryPick(copying),
                ..
            }) => Some(copying),
            _ => None,
        }
    }

    /// Whether a cherry-pick settled to what was here before, so finishing it makes no commit.
    pub fn copies_nothing(&self) -> bool {
        let is_its = |file: &FileChange| file.merged_in.is_some() || self.stopped_on(&file.path);
        self.copying().is_some_and(|copying| !copying.was_empty)
            && self.is_settled()
            && self.staged_count() == 0
            && !self.uncommitted.iter().any(is_its)
    }

    /// Whether Git has a merge, a rebase or a commit it's copying or undoing under way.
    fn is_under_way(&self) -> bool {
        self.unfinished().is_some() || self.picked().is_some()
    }

    /// Whether what's in progress stopped on the file at `path`, settled since or not.
    pub fn stopped_on(&self, path: &Path) -> bool {
        let in_progress = self.in_progress.as_ref();
        in_progress.is_some_and(|it| it.conflicted().iter().any(|it| it == path))
    }

    /// Whether the file at `path` is staged by settling it, and only so: it's conflicted, or what's
    /// left to finish stopped on it, whose commit needs it settled.
    pub fn stages_by_settling(&self, path: &Path) -> bool {
        self.file(path).is_some_and(FileChange::is_conflicted)
            || self.unfinished().is_some() && self.stopped_on(path)
    }

    /// Whether every file is staged and belongs to what's left to finish, so none of them can be
    /// unstaged.
    pub fn is_held(&self) -> bool {
        let held =
            |file: &FileChange| file.merged_in.is_some() || self.stages_by_settling(&file.path);
        self.staging() == Staging::Staged && self.uncommitted.iter().all(held)
    }

    pub fn rebasing(&self) -> Option<&Rebasing> {
        match &self.in_progress {
            Some(InProgress::Rebase(rebasing)) => Some(rebasing),
            _ => None,
        }
    }

    /// Whether Git can commit: nothing is conflicted, and something is staged or a merge is left
    /// to finish, which Git commits even when its files all match the branch's.
    pub(crate) fn can_commit(&self) -> bool {
        self.conflicted_count() == 0 && (self.staged_count() > 0 || self.merging().is_some())
    }

    /// Whether Tarkka offers to commit: Git would, and no rebase is in progress, which Continue
    /// commits for.
    pub fn offers_commit(&self) -> bool {
        self.can_commit() && self.rebasing().is_none()
    }

    /// Whether Git stashes the uncommitted work: something is uncommitted and nothing is
    /// conflicted. A merge in progress is dropped, though its conflicts are all resolved, and a
    /// rebase stays.
    pub(crate) fn can_stash(&self) -> bool {
        self.conflicted_count() == 0 && !self.uncommitted.is_empty()
    }

    /// Whether Tarkka offers to stash: Git would, and nothing is under way. Git's stash drops a
    /// merge or a cherry-pick, and takes the resolved files out from under a rebase.
    pub fn offers_stash(&self) -> bool {
        self.can_stash() && !self.is_under_way()
    }

    /// Whether Git can apply a stash: nothing is conflicted. A merge left to finish stays.
    pub fn can_apply_stash(&self) -> bool {
        self.conflicted_count() == 0
    }

    /// Whether Tarkka offers to bring back a stash: Git would, and no other stash's conflicts are
    /// being settled. Git forgets those then, and the stash that left them would stay.
    pub fn offers_stashed(&self) -> bool {
        let settling = matches!(self.in_progress, Some(InProgress::Settling(_)));
        self.can_apply_stash() && !settling
    }

    /// Whether Tarkka offers to revert a commit: nothing is conflicted, under way or being settled.
    pub fn offers_revert(&self) -> bool {
        self.conflicted_count() == 0 && self.in_progress.is_none()
    }

    pub fn can_abort_merge(&self) -> bool {
        self.merging().is_some()
    }

    /// Whether Git can check out a new branch at HEAD: nothing is under way. Conflicts a stash left
    /// come along, since the index stays as it is.
    pub fn can_start_branch(&self) -> bool {
        !self.is_under_way()
    }

    /// Whether Git can check out another branch here: nothing is conflicted or under way.
    pub fn can_switch(&self) -> bool {
        self.conflicted_count() == 0 && !self.is_under_way()
    }

    /// Whether Git can amend the branch's newest commit or take it off: the branch has one of
    /// its own, and nothing is conflicted or under way.
    pub fn can_rewrite(&self) -> bool {
        self.can_switch() && !self.commits.is_empty()
    }

    /// Whether the branch's newest commit can be taken off it and made again as it was: Git can
    /// rewrite it, and it isn't a merge, which committing its changes again would turn into an
    /// ordinary commit that no longer joins the two branches.
    pub fn can_undo_commit(&self) -> bool {
        self.can_rewrite() && self.commits.first().is_some_and(|newest| !newest.merge)
    }

    /// Whether Git can merge a branch in, or pull: nothing is conflicted or under way.
    pub fn can_merge(&self) -> bool {
        self.can_switch()
    }

    /// Whether Git can rebase the branch onto its upstream: it could merge, and nothing is
    /// uncommitted, which a rebase refuses to start over.
    pub fn can_rebase(&self) -> bool {
        self.can_merge() && self.uncommitted.is_empty()
    }

    /// Whether Git can go on with the rebase left to finish: nothing is conflicted.
    pub fn can_continue_rebase(&self) -> bool {
        self.rebasing().is_some() && self.conflicted_count() == 0
    }

    pub fn can_abort_rebase(&self) -> bool {
        self.rebasing().is_some()
    }

    /// Whether the merge or the cherry-pick can be committed, or the rebase go on: nothing is
    /// conflicted.
    pub fn can_finish(&self) -> bool {
        self.unfinished().is_some() && self.conflicted_count() == 0
    }

    /// Whether every conflict of what's in progress is settled, so the conflict screen can end it.
    pub fn is_settled(&self) -> bool {
        self.in_progress.is_some() && self.conflicted_count() == 0
    }

    /// Files with at least part of their change staged.
    pub fn staged_count(&self) -> usize {
        self.uncommitted
            .iter()
            .filter(|file| file.staging() != Staging::Unstaged)
            .count()
    }

    /// How much of the uncommitted work the next commit takes, across every file.
    pub fn staging(&self) -> Staging {
        let staged = |file: &FileChange| file.staging() == Staging::Staged;
        if !self.uncommitted.is_empty() && self.uncommitted.iter().all(staged) {
            Staging::Staged
        } else if self.staged_count() > 0 {
            Staging::Partly
        } else {
            Staging::Unstaged
        }
    }

    pub fn file(&self, path: &Path) -> Option<&FileChange> {
        self.uncommitted.iter().find(|file| file.path == path)
    }

    /// Puts every list of files in [`list_order`], where Git's own has new files last.
    pub(crate) fn sort_files(&mut self) {
        let by_path = |file: &FileChange| list_order(&file.path);
        self.uncommitted.sort_by_cached_key(by_path);
        if let Some(in_progress) = &mut self.in_progress {
            (in_progress.conflicted_mut()).sort_by_cached_key(|path| list_order(path));
        }
    }

    pub fn set_staged(&mut self, path: &Path, staged: bool) {
        if let Some(file) = self.uncommitted.iter_mut().find(|file| file.path == path) {
            file.set_staged(staged);
        }
    }

    /// Stages or unstages all of each uncommitted file at `paths`, in one pass over the files.
    pub fn set_staged_paths(&mut self, paths: &[PathBuf], staged: bool) {
        let paths: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
        for file in &mut self.uncommitted {
            if paths.contains(file.path.as_path()) {
                file.set_staged(staged);
            }
        }
    }

    /// Lists the uncommitted file at `path` as deleted, with that staged.
    pub fn delete_file(&mut self, path: &Path) {
        if let Some(file) = self.uncommitted.iter_mut().find(|file| file.path == path) {
            (file.index, file.worktree) = (Some(FileStatus::Deleted), None);
        }
    }

    /// Leaves the settled file at `path` conflicted, as Git lists it once its conflict is back.
    pub fn reopen_conflict(&mut self, path: &Path) {
        let at = match self.uncommitted.iter().position(|file| file.path == path) {
            Some(at) => at,
            None => {
                let after = |file: &FileChange| list_order(&file.path) < list_order(path);
                let at = self.uncommitted.partition_point(after);
                self.uncommitted
                    .insert(at, FileChange::at(path.to_path_buf()));
                at
            }
        };
        let file = &mut self.uncommitted[at];
        (file.index, file.worktree) = (None, Some(FileStatus::Conflicted));
    }

    /// The pathspecs that stage or unstage each uncommitted file at `paths` in Git's index. A
    /// rename unstages with the path it came from. Git refuses that path when staging, since the
    /// index no longer has it.
    pub fn staging_pathspecs(&self, paths: &[PathBuf], staged: bool) -> Vec<PathBuf> {
        let renamed: HashMap<&Path, &Path> = if staged {
            HashMap::new()
        } else {
            self.uncommitted
                .iter()
                .filter_map(|file| Some((file.path.as_path(), file.renamed_from.as_deref()?)))
                .collect()
        };
        let mut pathspecs = Vec::with_capacity(paths.len());
        for path in paths {
            if let Some(from) = renamed.get(path.as_path()) {
                pathspecs.push(from.to_path_buf());
            }
            pathspecs.push(path.clone());
        }
        pathspecs
    }

    pub fn set_all_staged(&mut self, staged: bool) {
        for file in &mut self.uncommitted {
            file.set_staged(staged);
        }
    }

    /// The stashes made on `branch`, newest first.
    pub fn stashes_on<'a>(&'a self, branch: &'a str) -> impl Iterator<Item = &'a Stash> {
        let on = move |stash: &&Stash| stash.branch.as_deref() == Some(branch);
        self.stashes.iter().filter(on)
    }

    pub fn commit(&self, sha: &str) -> Option<&Commit> {
        self.commits
            .iter()
            .chain(&self.earlier)
            .find(|commit| commit.sha == sha)
    }

    /// The file `key` names, when it's an uncommitted one.
    pub fn uncommitted_file(&self, key: &FileKey) -> Option<&FileChange> {
        let uncommitted = key.source == Source::Uncommitted;
        uncommitted.then(|| self.file(&key.path)).flatten()
    }
}

#[cfg(test)]
mod tests;
