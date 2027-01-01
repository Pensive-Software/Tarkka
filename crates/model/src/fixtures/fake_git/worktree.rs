//! One worktree as `FakeGit` keeps it: its files on disk, its index and HEAD, and the changes and
//! versions Git reads from them.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use gpui::SharedString;

use super::{
    rebase::{BeforeRebase, Diverged, Replay},
    revert::Revert,
};
use crate::{
    Base, ChangedFile, Changes, Commit, ConflictSide, Copying, Earlier, FileChange, FileOrigin,
    FileSource, FileStatus, FileVersions, FolderContents, Head, InProgress, Joining, LeftBy,
    LineDiff, Merged, Merging, Picked, Restored, Settling, Source, Tracking, Upstream, Version,
    fixtures::{Incoming, changes::AUTHOR},
    git_order,
};

/// Each file's contents, by its path.
pub type Tree = BTreeMap<PathBuf, Version>;

#[derive(Debug, Default)]
pub(crate) struct FakeWorktree {
    pub disk: Tree,
    /// What the next commit takes.
    pub index: Tree,
    /// The files as the newest commit has them.
    pub head: Tree,
    /// The branch's own commits since its base, newest first.
    pub commits: Vec<Recorded>,
    /// The base's commits from where the branch started, newest first.
    pub earlier: Vec<Recorded>,
    /// Each downloaded pull request's one commit, then the one it starts at.
    pub pull_requests: Vec<[Recorded; 2]>,
    pub base: Option<Base>,
    pub upstream: Option<Upstream>,
    pub in_progress: Option<InProgress>,
    /// Files with a conflict left to resolve, until they're staged or unstaged.
    pub conflicts: BTreeMap<PathBuf, ConflictStages>,
    /// The ones settled since, which Git keeps until the next merge.
    pub settled: BTreeMap<PathBuf, ConflictStages>,
    /// The branch with work this one lacks, and each file merging it changes.
    pub incoming: Option<(SharedString, Vec<Incoming>)>,
    /// The branch's commits and its upstream's, when each lacks the other's.
    pub diverged: Option<Diverged>,
    /// The commits the rebase or the cherry-pick left to finish hasn't got to.
    pub replaying: VecDeque<Replay>,
    /// The files of the commit a cherry-pick stopped on.
    pub copied: Vec<PathBuf>,
    pub before_rebase: Option<BeforeRebase>,
    pub replaced: Option<Replaced>,
    pub reverted: Option<Revert>,
    /// Folders `.gitignore` leaves out whole.
    pub ignored_folders: Vec<PathBuf>,
    /// Line counts for files whose versions are the ones they describe.
    pub described: Vec<Described>,
}

/// What the index keeps of a conflicted file besides ours, which HEAD has.
#[derive(Debug)]
pub(crate) struct ConflictStages {
    /// What both sides started from.
    pub base: Version,
    pub theirs: Version,
    /// The file as Git left it.
    pub on_disk: Version,
}

/// A commit, with each of its files' old and new versions in the order it lists them.
#[derive(Clone, Debug)]
pub(crate) struct Recorded {
    pub commit: Commit,
    pub files: Vec<FileChange>,
    pub versions: Vec<(Version, Version)>,
}

/// The commit the last amend replaced.
#[derive(Debug)]
pub(crate) struct Replaced {
    pub recorded: Recorded,
    pub parent: Option<SharedString>,
    /// HEAD's files as they were with it.
    pub head: Tree,
}

/// A change's line counts, which a file shows while its versions are `old` and `new`.
#[derive(Debug)]
pub(crate) struct Described {
    pub change: FileChange,
    pub old: Version,
    pub new: Version,
}

/// A file a stash set aside, with what HEAD, the index and the disk had there.
#[derive(Clone, Debug)]
pub(crate) struct SetAside {
    pub path: PathBuf,
    pub base: Option<Version>,
    pub index: Option<Version>,
    pub disk: Option<Version>,
}

impl FakeWorktree {
    /// The changes, with the commits and the base's that `earlier` asks for.
    pub fn changes(&self, earlier: Earlier) -> Changes {
        let listed = |it: &&Recorded| earlier.merges || !it.commit.merge;
        Changes {
            base: self.base.clone(),
            unknown_base: None,
            upstream: self.upstream.clone(),
            head: self.sha_at(0),
            uncommitted: self.uncommitted(),
            cut_off: false,
            commits: self.commits.iter().map(|it| it.commit.clone()).collect(),
            earlier: (self.earlier.iter().filter(listed))
                .take(earlier.count)
                .map(|it| it.commit.clone())
                .collect(),
            in_progress: self.in_progress_now(),
            stashes: Vec::new(),
        }
    }

    /// What's checked out once what happened here is counted: `head` without the commits made
    /// since, and the branch that's still there while a rebase of it is left to finish.
    pub fn head_now(&self, head: &Head) -> Head {
        let rebasing = matches!(self.in_progress, Some(InProgress::Rebase(_)));
        match (head, self.commits.first()) {
            (Head::Branch(branch), _) if rebasing => Head::Rebasing(branch.clone()),
            (Head::Detached(_), Some(newest)) => Head::Detached(newest.commit.sha.clone()),
            _ => head.clone(),
        }
    }

    /// What's in progress, with the files it stopped on, settled or not.
    fn in_progress_now(&self) -> Option<InProgress> {
        let mut in_progress = self.in_progress.clone();
        let conflicted = in_progress.as_mut()?.conflicted_mut();
        let files = self.conflicts.keys().chain(self.settled.keys());
        *conflicted = files.cloned().collect();
        conflicted.sort_by(|a, b| git_order(a).cmp(git_order(b)));
        in_progress
    }

    /// How its branch compares with its upstream, agreeing with what its changes say.
    pub fn tracking(&self) -> Option<Tracking> {
        let upstream = self.upstream.as_ref()?;
        let unpushed = self.commits.iter().filter(|it| !it.commit.pushed);
        Some(Tracking::Counts {
            ahead: unpushed.count(),
            behind: upstream.behind,
        })
    }

    /// What the index changes against HEAD, and what the disk changes against the index, in the
    /// order Git lists them.
    fn uncommitted(&self) -> Vec<FileChange> {
        let mut files = BTreeMap::new();
        for (path, renamed_from, status) in tree_changes(&self.head, &self.index, true) {
            let file = files
                .entry(path.clone())
                .or_insert_with(|| FileChange::at(path));
            (file.renamed_from, file.index) = (renamed_from, Some(status));
        }
        for (path, _, status) in tree_changes(&self.index, &self.unignored(), false) {
            let file = files
                .entry(path.clone())
                .or_insert_with(|| FileChange::at(path));
            file.worktree = Some(match status {
                FileStatus::Added => FileStatus::Untracked,
                status => status,
            });
        }
        for path in self.conflicts.keys() {
            let file = files
                .entry(path.clone())
                .or_insert_with(|| FileChange::at(path.clone()));
            match file.index {
                Some(_) => file.index = Some(FileStatus::Conflicted),
                None => file.worktree = Some(FileStatus::Conflicted),
            }
        }
        let mut files: Vec<_> = files
            .into_values()
            .map(|file| {
                let old = read(&self.head, old_path(&file));
                let new = read(&self.disk, &file.path);
                let merged_in = self.merged_in(&file.path);
                let file = self.counted(file, &old, &new);
                FileChange { merged_in, ..file }
            })
            .collect();
        files.sort_by(|a, b| git_order(&a.path).cmp(git_order(&b.path)));
        files
    }

    /// The files on disk that aren't in an ignored folder.
    pub fn unignored(&self) -> Tree {
        let mut files = self.disk.clone();
        files.retain(|path, _| !self.ignored_folders.iter().any(|it| path.starts_with(it)));
        files
    }

    pub fn read_folder(&self, folder: &Path) -> Result<FolderContents> {
        let mut contents = FolderContents::default();
        for path in self.disk.keys() {
            let Ok(inside) = path.strip_prefix(folder) else {
                continue;
            };
            let mut parts = inside.iter();
            match (parts.next(), parts.next()) {
                (Some(_), None) => contents.files.push(path.clone()),
                (Some(name), Some(_)) => contents.folders.push(folder.join(name)),
                (None, _) => bail!("{} isn't a folder", folder.display()),
            }
        }
        contents.folders.dedup();
        if contents == FolderContents::default() {
            bail!("no such folder: {}", folder.display());
        }
        Ok(contents)
    }

    /// What brought in the file at `path` without a conflict, if anything did.
    fn merged_in(&self, path: &Path) -> Option<Joining> {
        let in_progress = self.in_progress.as_ref()?;
        let brought_in = match in_progress {
            InProgress::Merge(merging) => {
                let incoming = self.incoming.as_ref();
                let incoming = incoming.filter(|(from, _)| *from == merging.from);
                incoming.is_some_and(|(_, files)| {
                    files.iter().any(|it| it.path == path && !it.conflicted)
                })
            }
            InProgress::Rebase(rebasing) => {
                let stopped_on = || self.conflicts.keys().chain(self.settled.keys());
                stopped_on().next().is_some()
                    && !stopped_on().any(|it| it == path)
                    && self.changed_by(rebasing).any(|it| it == path)
            }
            InProgress::Settling(Settling {
                left_by: LeftBy::CherryPick(_),
                ..
            }) => {
                let mut stopped_on = self.conflicts.keys().chain(self.settled.keys());
                !stopped_on.any(|it| it == path) && self.copied.iter().any(|it| it == path)
            }
            InProgress::Settling(_) => false,
        };
        in_progress.joining().filter(|_| brought_in)
    }

    /// `file` with the line counts a sample gives its versions, or else its lines
    /// counted.
    fn counted(&self, file: FileChange, old: &Version, new: &Version) -> FileChange {
        let described = self.described.iter().find(|described| {
            let change = &described.change;
            (&change.path, &change.renamed_from) == (&file.path, &file.renamed_from)
                && (&described.old, &described.new) == (old, new)
        });
        if let Some(Described { change, .. }) = described {
            return FileChange {
                added: change.added,
                removed: change.removed,
                ..file
            };
        }
        let (added, removed) = line_counts(old, new);
        FileChange {
            added,
            removed,
            ..file
        }
    }

    /// The commit at `sha`, listed or not.
    pub fn known_commit(&self, sha: &str) -> Option<&Recorded> {
        let replaced = self.replaced.iter().map(|it| &it.recorded);
        let here = self.commits.iter().chain(replaced).chain(&self.earlier);
        let mut known = here.chain(self.pull_requests.iter().flatten());
        known.find(|it| it.commit.sha == sha)
    }

    /// Both versions of `file` in `source`, unless that's a commit that doesn't have it.
    pub fn versions(&self, source: &Source, file: &ChangedFile) -> Option<FileVersions> {
        let (path, from) = (&file.path, file.old_path());
        let (old_origin, new_origin) = self.origins(source)?;
        let (old, new) = match source {
            Source::Uncommitted => (read(&self.head, from), read(&self.disk, path)),
            Source::Between { .. } => return None,
            Source::Commit(sha) => {
                let recorded = self.known_commit(sha)?;
                let files = || recorded.files.iter().zip(&recorded.versions);
                let (_, (_, new)) = files().find(|(file, _)| file.path == *path)?;
                let old = files().find(|(file, _)| old_path(file) == from);
                let old = old.map_or(Version::Missing, |(_, (old, _))| old.clone());
                (old, new.clone())
            }
        };
        Some(FileVersions {
            old,
            new,
            old_source: FileSource {
                path: from.to_path_buf(),
                origin: old_origin,
            },
            new_source: FileSource {
                path: path.clone(),
                origin: new_origin,
            },
        })
    }

    /// Where `source`'s old and new versions are read from, if it's this worktree's.
    pub fn origins(&self, source: &Source) -> Option<(FileOrigin, FileOrigin)> {
        match source {
            Source::Uncommitted => Some((
                FileOrigin::Commit(self.sha_at(0).map(Into::into)),
                FileOrigin::Worktree,
            )),
            Source::Commit(made) => {
                let mut commits = self.commits.iter().chain(&self.earlier);
                let listed = commits.position(|it| it.commit.sha == *made);
                let parent = match listed {
                    Some(at) => self.sha_at(at + 1),
                    None => {
                        let replaced = self.replaced.as_ref();
                        let replaced = replaced.filter(|it| it.recorded.commit.sha == *made)?;
                        replaced.parent.clone()
                    }
                };
                Some((
                    FileOrigin::Commit(parent.map(Into::into)),
                    FileOrigin::Commit(Some(made.to_string())),
                ))
            }
            Source::Between { .. } => None,
        }
    }

    /// The sha of the commit at `index`, counted from the branch's newest on into the base's.
    fn sha_at(&self, index: usize) -> Option<SharedString> {
        let mut listed = self.commits.iter().chain(&self.earlier);
        Some(listed.nth(index)?.commit.sha.clone())
    }

    /// Makes an empty file at `path`, unless a file or folder is there or a file is where a
    /// folder on the way would go.
    pub fn create(&mut self, path: &Path) -> Result<()> {
        let mut on_disk = self.disk.keys();
        if on_disk.any(|file| file.starts_with(path) || path.starts_with(file)) {
            bail!("{} already exists", path.display());
        }
        self.disk
            .insert(path.to_path_buf(), Version::Text(String::new()));
        Ok(())
    }

    /// Copies each file at `paths` into the index from the disk, or back from HEAD, which
    /// resolves its conflict either way.
    pub fn set_staged(&mut self, paths: &[PathBuf], staged: bool) -> Result<()> {
        let from = if staged { &self.disk } else { &self.head };
        let mut index = self.index.clone();
        for path in paths {
            if [&self.disk, &self.index, &self.head]
                .iter()
                .all(|tree| !tree.contains_key(path))
            {
                bail!("pathspec '{}' did not match any files", path.display());
            }
            set(&mut index, path, from.get(path).cloned());
        }
        self.index = index;
        for path in paths {
            self.settle(path);
        }
        Ok(())
    }

    fn settle(&mut self, path: &Path) {
        self.settled.extend(self.conflicts.remove_entry(path));
    }

    /// Makes the settled file at `path` conflicted again. The index then has ours of it, which
    /// HEAD has. One that's gone from the disk comes back as the side that kept it has it.
    pub fn reopen_conflict(&mut self, path: &Path) -> Result<()> {
        // What's settled stays recorded past the commit, where it no longer is a conflict.
        let in_progress = self.in_progress.is_some();
        let settled = in_progress
            .then(|| self.settled.remove_entry(path))
            .flatten();
        let Some(kept) = settled.or_else(|| self.conflicts.remove_entry(path)) else {
            bail!("{} has no conflict in the index", path.display());
        };
        if !self.disk.contains_key(path) {
            let theirs = Some(&kept.1.theirs).filter(|theirs| **theirs != Version::Missing);
            let side = self.head.get(path).or(theirs).cloned();
            set(&mut self.disk, path, side);
        }
        self.conflicts.extend([kept]);
        set(&mut self.index, path, self.head.get(path).cloned());
        Ok(())
    }

    /// [`Self::reopen_conflict`], with the file on disk as Git left it.
    pub fn restart_conflict(&mut self, path: &Path) -> Result<()> {
        self.reopen_conflict(path)?;
        let on_disk = self.conflicts[path].on_disk.clone();
        set(&mut self.disk, path, Some(on_disk));
        Ok(())
    }

    /// Leaves the file at `path` as `side` of its conflict has it, with that staged.
    pub fn take_side(&mut self, path: &Path, side: ConflictSide) -> Result<()> {
        self.reopen_conflict(path)?;
        let taken = match side {
            ConflictSide::Theirs => Some(self.conflicts[path].theirs.clone()),
            _ => self.head.get(path).cloned(),
        };
        let taken = taken.filter(|taken| *taken != Version::Missing);
        set(&mut self.disk, path, taken.clone());
        set(&mut self.index, path, taken);
        self.settle(path);
        Ok(())
    }

    /// Deletes the file or folder at `path` from the disk and the index, which resolves its
    /// conflicts.
    pub fn delete(&mut self, path: &Path) {
        let stays = |it: &PathBuf| !it.starts_with(path);
        self.disk.retain(|it, _| stays(it));
        self.index.retain(|it, _| stays(it));
        self.ignored_folders.retain(stays);
        let conflicted: Vec<_> = self.conflicts.keys().cloned().collect();
        for conflicted in conflicted.iter().filter(|it| !stays(it)) {
            self.settle(conflicted);
        }
    }

    /// Commits what's staged as the commit `sha`, with `message`'s first line as its title.
    pub fn commit(&mut self, sha: SharedString, message: &str) -> Result<()> {
        let changes = self.changes(Earlier::up_to(0));
        if !changes.can_commit() {
            match changes.conflicted_count() {
                0 => bail!("nothing is staged"),
                _ => bail!("a conflict is left to resolve"),
            }
        }
        let recorded = self.record(&self.head, sha, message)?;
        self.commits.insert(0, recorded);
        self.head = self.index.clone();
        let merged = changes.merging().map(|merging| &merging.from);
        self.incoming
            .take_if(|(branch, _)| Some(&*branch) == merged);
        self.end_merge();
        Ok(())
    }

    /// Replaces the newest commit with the commit `sha`, which also takes what's staged, and
    /// returns the sha of the one it replaced.
    pub fn amend(&mut self, sha: SharedString, message: &str) -> Result<SharedString> {
        let Some(parent) = self.parent_tree() else {
            bail!("a merge or a conflict is left to finish, or there's no commit to amend");
        };
        let mut amended = self.record(&parent, sha, message)?;
        amended.commit.merge = self.commits[0].commit.merge;
        let recorded = std::mem::replace(&mut self.commits[0], amended);
        let sha = recorded.commit.sha.clone();
        self.replaced = Some(Replaced {
            recorded,
            parent: self.sha_at(1),
            head: std::mem::replace(&mut self.head, self.index.clone()),
        });
        Ok(sha)
    }

    /// Puts back the commit at `sha` that the last amend replaced. The index stays as it is.
    pub fn undo_amend(&mut self, sha: &str) -> Result<()> {
        match self.replaced.take() {
            Some(replaced) if replaced.recorded.commit.sha == sha && !self.commits.is_empty() => {
                self.commits[0] = replaced.recorded;
                self.head = replaced.head;
                Ok(())
            }
            other => {
                self.replaced = other;
                bail!("there's no commit {sha}")
            }
        }
    }

    /// Takes the newest commit off the branch. The index stays, so its changes are staged.
    pub fn undo_commit(&mut self) -> Result<()> {
        let Some(parent) = self.parent_tree() else {
            bail!("a merge or a conflict is left to finish, or there's no commit to undo");
        };
        if self.commits[0].commit.merge {
            bail!("the newest commit is a merge, which committing again wouldn't make");
        }
        self.commits.remove(0);
        self.head = parent;
        self.replaced = None;
        Ok(())
    }

    /// The files as the commit before the newest has them, when the changes say the newest can
    /// be rewritten: HEAD's, with each file the newest commit changed as it was before.
    fn parent_tree(&self) -> Option<Tree> {
        let newest = self
            .commits
            .first()
            .filter(|_| self.changes(Earlier::up_to(0)).can_rewrite())?;
        let mut tree = self.head.clone();
        for (file, (old, _)) in newest.files.iter().zip(&newest.versions) {
            tree.remove(&file.path);
            let old = (*old != Version::Missing).then(|| old.clone());
            set(&mut tree, old_path(file), old);
        }
        Some(tree)
    }

    /// The commit `sha` that takes the index over the files in `from`, with `message`'s first
    /// line as its title.
    pub(super) fn record(&self, from: &Tree, sha: SharedString, message: &str) -> Result<Recorded> {
        let message = message.trim();
        let (title, description) = message.split_once('\n').unwrap_or((message, ""));
        if title.trim().is_empty() {
            bail!("the commit message is empty");
        }
        let staged = tree_changes(from, &self.index, true);
        let (files, versions) = staged
            .into_iter()
            .map(|(path, renamed_from, status)| {
                let file = FileChange {
                    renamed_from,
                    index: Some(status),
                    ..FileChange::at(path)
                };
                let old = read(from, old_path(&file));
                let new = read(&self.index, &file.path);
                (self.counted(file, &old, &new), (old, new))
            })
            .unzip::<_, _, Vec<_>, _>();
        let description = description.trim();
        let commit = Commit {
            sha,
            author: AUTHOR.into(),
            title: title.trim().to_owned().into(),
            description: (!description.is_empty())
                .then(|| SharedString::from(description.to_owned())),
            pushed: false,
            merge: matches!(self.in_progress, Some(InProgress::Merge(_))),
        };
        Ok(Recorded {
            commit,
            files,
            versions,
        })
    }

    /// Ends a merge left to finish or conflicts left to settle, as a commit or a stash does. A
    /// rebase stays.
    fn end_merge(&mut self) {
        if !matches!(self.in_progress, Some(InProgress::Rebase(_))) {
            self.in_progress = None;
        }
    }

    /// Makes the conflicts here ones `left_by` left, with the marker lines Git writes for those.
    pub fn leave_conflicts(&mut self, left_by: LeftBy) {
        let names = match &left_by {
            LeftBy::Stash => ["Updated upstream".to_owned(), "Stashed changes".to_owned()],
            LeftBy::CherryPick(Copying { picked, .. }) => {
                let Picked { sha, message } = picked;
                let title = message.lines().next().unwrap_or_default();
                ["HEAD".to_owned(), format!("{sha} ({title})")]
            }
            LeftBy::Revert(Picked { sha, message }) => {
                let title = message.split('"').nth(1).unwrap_or_default();
                ["HEAD".to_owned(), format!("parent of {sha} ({title})")]
            }
            LeftBy::Unknown => ["ours".to_owned(), "theirs".to_owned()],
        };
        let incoming = self.incoming.iter().flat_map(|(_, files)| files);
        self.copied = incoming.map(|file| file.path.clone()).collect();
        for (path, stages) in &mut self.conflicts {
            let on_disk = self.disk.get_mut(path);
            for version in on_disk.into_iter().chain([&mut stages.on_disk]) {
                if let Version::Text(text) = version {
                    *text = renamed(text, &names);
                }
            }
        }
        self.start_settling(left_by);
    }

    /// Leaves every file as HEAD has it and takes untracked ones away, as `git reset --hard` and
    /// `git clean` do.
    pub fn put_back(&mut self) {
        self.abort_merge();
        self.set_aside();
    }

    /// Forgets the conflicts a stash left, which are settled.
    pub fn end_settling(&mut self) {
        self.settled.clear();
        self.end_merge();
    }

    /// Commits what `files` have before `branch` is merged, which has the rest of their changes.
    pub fn start_behind(&mut self, branch: &str, files: Vec<Incoming>) {
        for Incoming { path, ours, .. } in &files {
            let ours = (*ours != Version::Missing).then_some(ours);
            for tree in [&mut self.head, &mut self.index, &mut self.disk] {
                set(tree, path, ours.cloned());
            }
        }
        self.incoming = Some((branch.to_owned().into(), files));
    }

    /// Empty before the first commit.
    pub fn head_sha(&self) -> SharedString {
        let newest = self.commits.first();
        newest.map(|it| it.commit.sha.clone()).unwrap_or_default()
    }

    /// Merges `branch`, which stops on the conflicts it brings in, or is done when this branch has
    /// all of it.
    pub fn merge(&mut self, branch: &str) -> Result<Merged> {
        let Some((from, files)) = self.incoming.as_ref().filter(|(from, _)| from == branch) else {
            return Ok(Merged::Done);
        };
        let edited = |file: &Incoming| self.disk.get(&file.path) != self.head.get(&file.path);
        if self.index != self.head || files.iter().any(edited) {
            bail!("Your local changes to the following files would be overwritten by merge");
        }
        self.in_progress = Some(InProgress::Merge(Merging {
            joins: [self.head_sha(), from.clone()],
            from: from.clone(),
            message: format!("Merge branch '{from}'").into(),
            conflicted: Vec::new(),
        }));
        self.settled.clear();
        for file in files.clone() {
            let merged = (file.merged != Version::Missing).then_some(file.merged);
            set(&mut self.disk, &file.path, merged.clone());
            if let Some(on_disk) = merged.clone().filter(|_| file.conflicted) {
                let left = ConflictStages {
                    base: file.base,
                    theirs: file.theirs,
                    on_disk,
                };
                self.conflicts.insert(file.path, left);
            } else {
                set(&mut self.index, &file.path, merged);
            }
        }
        Ok(Merged::Conflicted)
    }

    /// Puts each file the merge brought in back as HEAD has it, and ends the merge. The rest of
    /// what's staged goes too, as Git has it.
    pub fn abort_merge(&mut self) {
        let mut merged = self.staged_paths();
        merged.extend(std::mem::take(&mut self.conflicts).into_keys());
        self.leave_as_committed(merged);
        self.settled.clear();
        self.in_progress = None;
    }

    /// Every changed file, untracked ones too, with what the index and the disk had, leaving each
    /// as HEAD has it, and no merge in progress, as Git's stash leaves it.
    pub fn set_aside(&mut self) -> Vec<SetAside> {
        self.end_merge();
        let changed = self.changed_paths();
        self.leave_as_committed(changed)
    }

    /// [`Self::set_aside`] for the changed files among `paths` alone, which leaves a merge in
    /// progress as it is.
    pub fn set_aside_at(&mut self, paths: &[PathBuf]) -> Vec<SetAside> {
        let mut changed = self.changed_paths();
        changed.retain(|path| paths.contains(path));
        self.leave_as_committed(changed)
    }

    pub fn deletion_is_staged(&self, paths: &[PathBuf]) -> bool {
        let staged =
            |path: &&PathBuf| self.head.contains_key(*path) && !self.index.contains_key(*path);
        paths.iter().any(|path| staged(&path))
    }

    /// Leaves each file at `paths` as HEAD has it, and returns what the index and the disk had.
    fn leave_as_committed(&mut self, paths: BTreeSet<PathBuf>) -> Vec<SetAside> {
        let mut set_aside = Vec::with_capacity(paths.len());
        for path in paths {
            let committed = self.head.get(&path).cloned();
            let index = set(&mut self.index, &path, committed.clone());
            let disk = set(&mut self.disk, &path, committed.clone());
            set_aside.push(SetAside {
                path,
                base: committed,
                index,
                disk,
            });
        }
        set_aside
    }

    /// Puts back `files` a stash set aside, refusing when one of them has changed. One committed
    /// differently since conflicts, all of it as one conflict, and then a new file is left out where
    /// there's one already.
    pub fn bring_back(&mut self, files: &[SetAside]) -> Result<Restored> {
        let changed = self.changed_paths();
        let conflicts = |file: &SetAside| {
            let ours = self.head.get(&file.path);
            ours != file.base.as_ref() && ours != file.disk.as_ref() && file.base != file.disk
        };
        let conflicted: Vec<_> = files.iter().filter(|it| conflicts(it)).cloned().collect();
        let is_new = |file: &SetAside| file.base.is_none() && file.index.is_none();
        let (in_the_way, free): (Vec<_>, Vec<_>) =
            (files.iter()).partition(|file| changed.contains(&file.path));
        let refused = in_the_way
            .iter()
            .find(|file| conflicted.is_empty() || !is_new(file));
        if let Some(SetAside { path, .. }) = refused {
            bail!("{} would be overwritten", path.display());
        }
        for file in free {
            set(&mut self.index, &file.path, file.index.clone());
            set(&mut self.disk, &file.path, file.disk.clone());
        }
        // Git forgets settled conflicts whenever it brings back a stash.
        if let Some(InProgress::Settling(_)) = self.in_progress {
            self.end_settling();
        }
        if conflicted.is_empty() {
            return Ok(Restored::Clean);
        }
        for file in conflicted {
            let ours = self.head.get(&file.path).cloned();
            let on_disk = popped_onto(ours.as_ref(), file.disk.as_ref());
            set(&mut self.index, &file.path, ours);
            set(&mut self.disk, &file.path, Some(on_disk.clone()));
            let stages = ConflictStages {
                base: file.base.unwrap_or(Version::Missing),
                theirs: file.disk.unwrap_or(Version::Missing),
                on_disk,
            };
            self.conflicts.insert(file.path, stages);
        }
        let merged = match self.in_progress {
            Some(_) => None,
            None => self.start_settling(LeftBy::Stash).merged,
        };
        let whole = in_the_way.is_empty();
        Ok(Restored::Conflicted { merged, whole })
    }

    /// Takes the conflicts as left by something with no merge or rebase to finish. The files are
    /// added when they're read.
    pub fn start_settling(&mut self, left_by: LeftBy) -> Settling {
        // Git names a tree by what's in it.
        let mut merged = DefaultHasher::new();
        for (path, stages) in &self.conflicts {
            (path, format!("{:?}", stages.on_disk)).hash(&mut merged);
        }
        let settling = Settling {
            left_by,
            merged: Some(format!("{:040x}", merged.finish()).into()),
            conflicted: Vec::new(),
        };
        self.in_progress = Some(InProgress::Settling(settling.clone()));
        settling
    }

    fn staged_paths(&self) -> BTreeSet<PathBuf> {
        let mut paths = self.changed_paths();
        paths.retain(|path| self.index.get(path) != self.head.get(path));
        paths
    }

    fn changed_paths(&self) -> BTreeSet<PathBuf> {
        let trees = [&self.disk, &self.index, &self.head];
        let paths = trees.into_iter().flat_map(BTreeMap::keys);
        paths
            .filter(|path| {
                let committed = self.head.get(*path);
                self.index.get(*path) != committed || self.disk.get(*path) != committed
            })
            .cloned()
            .collect()
    }
}

/// `text` with its marker lines naming the sides `ours` and `theirs`.
fn renamed(text: &str, [ours, theirs]: &[String; 2]) -> String {
    let named = |line: &str| match line {
        line if line.starts_with("<<<<<<< ") => format!("<<<<<<< {ours}\n"),
        line if line.starts_with(">>>>>>> ") => format!(">>>>>>> {theirs}\n"),
        line => line.to_owned(),
    };
    text.split_inclusive('\n').map(named).collect()
}

/// What's on disk where a stash's version meets one committed since: the two between markers, or the
/// only one that has text.
pub(super) fn popped_onto(ours: Option<&Version>, theirs: Option<&Version>) -> Version {
    match (ours, theirs) {
        (Some(Version::Text(ours)), Some(Version::Text(theirs))) => Version::Text(format!(
            "<<<<<<< Updated upstream\n{ours}=======\n{theirs}>>>>>>> Stashed changes\n"
        )),
        (ours, theirs) => ours.or(theirs).cloned().unwrap_or(Version::Missing),
    }
}

/// What `to` changes against `from`, as each path, the path a rename came from, and its status.
/// With `renames`, a deleted file pairs with an added one that's the same, or else with one when at
/// least half their lines match, as Git pairs them.
pub(super) fn tree_changes(
    from: &Tree,
    to: &Tree,
    renames: bool,
) -> Vec<(PathBuf, Option<PathBuf>, FileStatus)> {
    let mut deleted: Vec<&PathBuf> = from.keys().filter(|it| !to.contains_key(*it)).collect();
    let find = |deleted: &[&PathBuf], matches: &dyn Fn(&Version) -> bool| {
        let mut deleted = deleted.iter();
        deleted.position(|old| renames && matches(&from[*old]))
    };
    let mut changes = Vec::new();
    for (path, new) in to {
        let (renamed_from, status) = match from.get(path) {
            Some(old) if old == new => continue,
            Some(_) => (None, FileStatus::Modified),
            None => match find(&deleted, &|old| old == new)
                .or_else(|| find(&deleted, &|old| similar(old, new)))
            {
                Some(at) => (Some(deleted.remove(at).clone()), FileStatus::Renamed),
                None => (None, FileStatus::Added),
            },
        };
        changes.push((path.clone(), renamed_from, status));
    }
    let deleted = deleted.into_iter().cloned();
    changes.extend(deleted.map(|path| (path, None, FileStatus::Deleted)));
    changes
}

/// Whether at least half of the lines of `old` and `new` together are ones they share.
fn similar(old: &Version, new: &Version) -> bool {
    let (Version::Text(old), Version::Text(new)) = (old, new) else {
        return false;
    };
    let lines = old.lines().count() + new.lines().count();
    let changed: usize = LineDiff::new(old, new)
        .changes
        .iter()
        .map(|change| change.old.len() + change.new.len())
        .sum();
    lines > changed && 2 * (lines - changed) >= lines
}

/// The lines `new` adds and removes from `old`. A binary file has none.
pub fn line_counts(old: &Version, new: &Version) -> (usize, usize) {
    fn text(version: &Version) -> Option<&str> {
        match version {
            Version::Text(text) => Some(text),
            Version::Missing => Some(""),
            Version::Binary(_) => None,
        }
    }
    let (Some(old), Some(new)) = (text(old), text(new)) else {
        return (0, 0);
    };
    let changes = LineDiff::new(old, new).changes;
    let counted = |side: fn(&crate::ChangedLines) -> usize| changes.iter().map(side).sum();
    (counted(|it| it.new.len()), counted(|it| it.old.len()))
}

pub(crate) fn old_path(file: &FileChange) -> &Path {
    file.renamed_from.as_deref().unwrap_or(&file.path)
}

pub(crate) fn read(tree: &Tree, path: &Path) -> Version {
    tree.get(path).cloned().unwrap_or(Version::Missing)
}

/// Leaves `tree` with `version` at `path`, or nothing there, and returns what was.
pub(crate) fn set(tree: &mut Tree, path: &Path, version: Option<Version>) -> Option<Version> {
    match version {
        Some(version) => tree.insert(path.to_path_buf(), version),
        None => tree.remove(path),
    }
}
