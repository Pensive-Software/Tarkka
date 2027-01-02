//! The trait that Git backends implement, and the repository it reads.

use std::{
    collections::HashSet,
    fmt::Debug,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use gpui::SharedString;

use crate::{
    Blame, Blamed, Branch, Changes, Commit, ConflictSide, FileChange, FileVersions, FolderContents,
    ForgeRepository, GitProblem, Loss, PullRequestSummary, RemoteBranch, Source, TomlFile, Trust,
    Unmerged, Version, Worktree, WorktreeFiles,
};

/// Calls block, so models run them off the UI thread. Each call that runs Git takes the
/// repository's [`Trust`].
pub trait GitBackend: Send + Sync + Debug {
    /// Looks for a Git to run, again if none could be used before, and says why when none can.
    fn problem(&self) -> Option<GitProblem>;
    /// Reads the repository that contains `path`.
    fn repository(&self, path: &Path, trust: Trust) -> Result<Repository>;
    /// Where `repository` lists the worktree that the folder at `path` is in, or its root when
    /// it's in none of them. `path` can be as the user gave it, relative or through a symlink,
    /// though Git lists real paths.
    fn worktree_at(&self, repository: &Repository, path: &Path) -> PathBuf;
    /// Keeps `id` in the Git config of the repository at `path`, where its worktrees all read it.
    /// Git never commits it. It's kept in a restricted repository too, since setting it runs
    /// nothing.
    fn set_project_id(&self, path: &Path, trust: Trust, id: &str) -> Result<()>;
    /// Makes a trust key and keeps it in the Git config of the repository at `path`, unless it
    /// keeps one already, and returns the key it keeps. Like the project id, keeping it runs
    /// nothing.
    fn make_trust_key(&self, path: &Path, trust: Trust) -> Result<String>;
    /// The trust key the repository at `path` keeps now, if it can be read. It takes no [`Trust`],
    /// since reading it runs nothing and is what decides that.
    fn trust_key(&self, path: &Path) -> Option<String>;

    /// Reads the uncommitted changes and the branch's commits in the worktree at `worktree`, with
    /// each file's line counts but not its lines, then the base's commits from where the branch
    /// started that `earlier` asks for. The base is the branch named `base` when the repository
    /// has it, and otherwise a guess.
    fn changes(
        &self,
        worktree: &Path,
        trust: Trust,
        earlier: Earlier,
        base: Option<&str>,
    ) -> Result<Changes>;

    /// Lists every commit up to HEAD, newest first but never one before its children. Each says it's
    /// pushed, whether or not it is. Fails before the first commit.
    fn history(&self, worktree: &Path, trust: Trust) -> Result<Vec<Commit>>;

    /// Reads both versions of each of `files` in `source`, in their order, with one result each,
    /// so a file that can't be read doesn't fail the others. Fails when nothing in `source` can be
    /// read. Retains each original path and resolves committed origins once, before reading
    /// their bytes, so moving HEAD cannot relabel a snapshot from another revision.
    fn versions(
        &self,
        worktree: &Path,
        trust: Trust,
        source: &Source,
        files: &[ChangedFile],
    ) -> Result<Vec<Result<FileVersions>>>;

    /// Reads what the commit at `sha`, in full, changes from the first commit before it, whether or
    /// not the changes list it. Fails when the repository lacks it.
    fn commit_changes(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<CommitChanges>;

    /// The files that any of `commits` changes, by their paths after it. None of them is a merge.
    fn changed_paths(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &[&str],
    ) -> Result<HashSet<PathBuf>>;

    /// Reads which commit each line of `file` is from, following its renames. That can take seconds
    /// for a long file with a long history. Fails when the commit doesn't have it.
    fn blame(&self, worktree: &Path, trust: Trust, file: &Blamed) -> Result<Blame>;

    /// Lists what a pull request changes, from where its branch left the base to its head, and
    /// downloads its commits first when the repository lacks them. Only the download needs a
    /// trusted repository, and Git may ask for a password for it.
    ///
    /// It's always the commits `commits` names, even once the pull request has newer ones, so read
    /// the forge again for those. Fails when a force push replaced the head and the forge no
    /// longer gives it out.
    ///
    /// No branch, remote branch, tag or `FETCH_HEAD` changes. Since no ref leads to them, Git
    /// deletes the commits some weeks later, and the next call downloads them again.
    fn pull_request_changes(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &PullRequestCommits,
    ) -> Result<Comparison>;

    /// Puts the files of the commit `sha` in a folder of their own in `folder`, for a program that
    /// needs them on disk, such as a language server. Nothing else holds the one it picks, and it
    /// writes only the files that differ from those the last commit left there, so what a program
    /// built from the rest stays good. Only a trusted repository allows it, which must have the
    /// commit.
    ///
    /// It's no worktree of the repository, which lists none for it, and has no `.git`. No hook or
    /// filter the config names runs, so a file kept in Git LFS is its pointer, and submodules are
    /// left empty.
    fn check_out_apart(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        folder: &Path,
    ) -> Result<CheckedOut>;

    /// Reads the two sides of the file at `path` as Git's index holds them, whether its conflict
    /// is left or settled. Fails when it had none.
    fn conflict_sides(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<ConflictSides>;

    /// Makes the file at `path` conflicted again if it was settled, and leaves its text on disk.
    /// One that a side deleted, and that's gone from the disk, comes back as the other side has
    /// it. Fails when it had no conflict, when Git no longer keeps its sides, and once the merge
    /// or the rebase that left it has gone on.
    fn reopen_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()>;

    /// Puts the file at `path` back as Git left it, on disk and conflicted, whatever became of it
    /// since. The names its markers give the sides can differ. Fails as [`Self::reopen_conflict`]
    /// does.
    fn restart_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()>;

    /// Settles the conflict of the file at `path` by taking all of it from `side`, over what's on
    /// disk. It's staged as that side has it, or deleted when that side deleted it. Fails as
    /// [`Self::reopen_conflict`] does.
    fn take_side(
        &self,
        worktree: &Path,
        trust: Trust,
        path: &Path,
        side: ConflictSide,
    ) -> Result<()>;

    /// Lists every file in the worktree at `worktree`, and what `.gitignore` leaves out.
    fn files(&self, worktree: &Path, trust: Trust) -> Result<WorktreeFiles>;

    /// Lists what's directly in the folder at `path` in the worktree. Fails when none is there.
    fn read_folder(&self, worktree: &Path, path: &Path) -> Result<FolderContents>;

    /// Reads the file at `path` in the worktree as it is on disk.
    fn read_file(&self, worktree: &Path, path: &Path) -> Result<Version>;

    /// Where the file at `path` in the worktree really is once links are followed, as a path in the
    /// worktree too. Fails when no file is there, and when a link or a `..` leads out of the
    /// worktree or into a `.git`. Nothing outside the worktree is asked for.
    fn linked_file(&self, worktree: &Path, path: &Path) -> Result<PathBuf>;

    /// The bytes of the file that [`Self::linked_file`] finds. Fails without reading it when it has
    /// more than `most`.
    fn read_linked(&self, worktree: &Path, path: &Path, most: u64) -> Result<Vec<u8>>;

    /// Each `.toml` file in the worktree's `folder`, sorted by name. Unreadable files are left out, and a folder that doesn't exist has none.
    fn toml_files(&self, worktree: &Path, folder: &Path) -> Result<Vec<TomlFile>>;

    /// Replaces what the file at `path` in the worktree has with `contents`.
    fn write_file(&self, worktree: &Path, path: &Path, contents: &[u8]) -> Result<()>;

    /// Creates an empty file at `path` in the worktree, along with any folder it needs. Fails,
    /// leaving it alone, when a file or folder is already there.
    fn create_file(&self, worktree: &Path, path: &Path) -> Result<()>;

    /// Stages all of each file at `paths`, relative to the worktree's root, or unstages it back
    /// to its committed state. A path can be a deleted file. Unstaging a rename takes the path it
    /// came from too, but staging one doesn't: the index no longer has that path, so Git refuses
    /// it.
    fn set_staged(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        staged: bool,
    ) -> Result<()>;

    /// Deletes the file or folder at `path`, relative to the worktree's root, from the disk and the
    /// index, which resolves the conflicts left in it. Edits and files no commit has go too.
    fn delete_file(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()>;

    /// Commits what's staged in the worktree, with `message`'s first line as the title and the
    /// rest as the description. Fails with nothing staged, an empty message, or a conflict left
    /// to resolve.
    fn commit(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()>;

    /// Replaces the branch's newest commit with one that also takes what's staged, under
    /// `message`, and returns the sha of the commit it replaced, for [`Self::undo_amend`]. Fails
    /// with an empty message, when the branch has no commit of its own, and while a merge or a
    /// conflict is left to finish.
    fn amend(&self, worktree: &Path, trust: Trust, message: &str) -> Result<String>;

    /// Puts back the commit at `sha` that an amend replaced, and leaves what the amend took
    /// staged again.
    fn undo_amend(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()>;

    /// Takes the branch's newest commit off it and leaves that commit's changes staged, beside
    /// whatever was staged already. Fails when the branch has no commit of its own, while a
    /// merge or a conflict is left to finish, and when that commit is a merge, whose changes
    /// would commit again as an ordinary commit.
    fn undo_commit(&self, worktree: &Path, trust: Trust) -> Result<()>;

    /// Stages the opposite of what the commit at `sha` changed, beside whatever was staged already.
    /// For a merge that's everything it brought in. It stops where the files have moved on since,
    /// and leaves the conflicts to settle. Fails, changing nothing, when a file it needs has edits
    /// that aren't staged, when one Git doesn't track, ignored or not, is where it would put one
    /// back, while a conflict is left, and when there's nothing left to take out.
    fn revert(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<Reverted>;

    /// Puts back the files `reverted` changed and leaves every other one, staged or not. Its
    /// conflicts go, with how they were settled. Fails, changing nothing, when something else ended
    /// them, or when another file it changed has changed since, one it deleted made again included.
    fn undo_revert(&self, worktree: &Path, trust: Trust, reverted: &Reverted) -> Result<()>;

    /// Downloads what the remotes have, so the changes can say how far behind the upstream is.
    /// Returns whether a remote branch moved.
    fn fetch(&self, worktree: &Path, trust: Trust, prompts: Prompts) -> Result<bool>;

    /// Moves the branch up to its upstream. Fails rather than merge or rebase when both have
    /// commits the other doesn't, and while a merge is left to finish. Returns whether the branch
    /// moved.
    fn pull(&self, worktree: &Path, trust: Trust) -> Result<bool>;

    /// Brings in an upstream the branch has diverged from, by merging it in with Git's message or
    /// by rebasing the branch's commits onto it. Either stops on conflicts, which it leaves to
    /// resolve. Git refuses while something is left to finish, and a rebase while anything is
    /// uncommitted.
    fn pull_with(&self, worktree: &Path, trust: Trust, how: Reconcile) -> Result<Merged>;

    /// Goes on with the rebase left to finish, committing the commit that stopped as it's now
    /// resolved, with its own message. Stops again on the next commit that conflicts. Fails with
    /// no rebase, and while a conflict is left to resolve.
    fn continue_rebase(&self, worktree: &Path, trust: Trust) -> Result<Merged>;

    /// Puts the branch and the worktree back as they were before the rebase left to finish.
    /// Fails with none.
    fn abort_rebase(&self, worktree: &Path, trust: Trust) -> Result<()>;

    /// Sends the branch's commits to its upstream, setting one up on the repository's remote when
    /// the branch has none. Returns false when there was nothing to send.
    fn push(&self, worktree: &Path, trust: Trust) -> Result<bool>;

    /// Checks out a branch in the worktree. Uncommitted changes come along, and Git refuses when
    /// they'd be overwritten, when the branch is checked out in another worktree, or while a merge
    /// is left to finish. A new branch fails when its name is taken or isn't one Git allows.
    fn check_out(&self, worktree: &Path, trust: Trust, checkout: &Checkout) -> Result<()>;

    /// Clones the repository at `url` into `path`, making the folders above it. Git refuses a
    /// `path` that already has files in it, and removes what it made when the clone fails.
    /// Submodules aren't cloned. Nothing in the new repository runs, since it isn't trusted yet.
    fn clone_repository(&self, url: &str, path: &Path) -> Result<()>;

    /// Makes an empty repository at `path`, making the folders above it. Refuses a `path` that
    /// already has files in it, so it never takes over a folder that's in use.
    fn init(&self, path: &Path) -> Result<()>;

    /// Adds a worktree at `folder` with a branch checked out, as [`Self::check_out`] would in
    /// `worktree`, and returns its path as the repository lists it, which resolves any symlink in
    /// `folder`. It's refused, creating no branch, when `folder` has files in it, and when the
    /// branch is checked out in another worktree.
    fn add_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        checkout: &Checkout,
    ) -> Result<PathBuf>;

    /// Deletes the linked worktree at `folder`, with the files in it, run from the worktree at
    /// `worktree`. One with uncommitted changes or untracked files is refused, and so is one on a
    /// detached head with commits no branch or tag has, unless `loss` accepts losing them. The
    /// main worktree is always refused.
    fn remove_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        loss: Loss,
    ) -> Result<()>;

    /// Deletes the local branch `branch`. It's refused while a worktree has it checked out, and
    /// when it has commits the base lacks, counted as [`Self::unmerged`] counts them against
    /// `base`, unless `loss` accepts losing them.
    fn delete_branch(
        &self,
        worktree: &Path,
        trust: Trust,
        branch: &str,
        base: Option<&str>,
        loss: Loss,
    ) -> Result<()>;

    /// The commits each local branch has that the base branch lacks, in the repository that
    /// contains `path`. The base is the branch named `base` when the repository has it, and
    /// otherwise a guess, as in [`Self::changes`]. Its copies on `origin` count too.
    fn unmerged(&self, path: &Path, trust: Trust, base: Option<&str>) -> Result<Unmerged>;

    /// Merges the local or remote branch `branch` into the worktree's, committing the merge with
    /// Git's message unless it stops on conflicts, which it leaves to resolve. Git refuses when
    /// uncommitted changes would be overwritten, and while a merge is left to finish.
    fn merge(&self, worktree: &Path, trust: Trust, branch: &str) -> Result<Merged>;

    /// Puts the worktree back as it was before the merge left to finish. Fails with none.
    fn abort_merge(&self, worktree: &Path, trust: Trust) -> Result<()>;

    /// Ends the [`Settling`](crate::Settling) in progress: Git forgets its conflicts, so none can be
    /// reopened, and every file and what's staged stay as they are. A revert is then over, so Git
    /// switches branches again, unless it's one of several left to undo. Fails while a conflict is
    /// left. Drops the stash `popped` too, if it's still there, and fails when the conflicts aren't
    /// the ones it left.
    fn end_settling(&self, worktree: &Path, trust: Trust, popped: Option<&Popped>) -> Result<()>;

    /// Sets aside every uncommitted change in the worktree, untracked files too but not ignored
    /// ones, as a stash with `message`, and leaves nothing uncommitted. Fails when there's nothing
    /// to stash, and while a conflict is left to resolve. A merge in progress ends, as Git's stash
    /// ends it.
    fn stash(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()>;

    /// Brings back the stash at `sha`, with its staged files staged again when nothing is staged
    /// and Git can do that. A conflict leaves its files to resolve and keeps the stash, even when
    /// popping. Fails when there's no such stash, and when the stash would overwrite uncommitted
    /// changes, which Git may refuse partway through.
    fn restore_stash(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        restore: Restore,
    ) -> Result<Restored>;

    /// Deletes the stash at `sha` without bringing it back.
    fn drop_stash(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()>;

    /// Sets aside the uncommitted changes to the files at `paths`, staged and unstaged, as a
    /// stash with `message`, and returns its sha, so [`Self::restore_stash`] can undo it. Each
    /// file is left as the last commit has it, which deletes one no commit has. A renamed file
    /// needs the path it came from too. Fails when none of them has a change, while a conflict
    /// is left to resolve, and when one of them is a deletion that's staged, which Git's stash
    /// can't set aside on its own: unstage it first, and stage it again once it's back.
    fn discard(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        message: &str,
    ) -> Result<String>;
}

/// A file to read both versions of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: PathBuf,
    /// Where its old version is, when that's another path. A renamed file has none at its own.
    pub renamed_from: Option<PathBuf>,
}

impl ChangedFile {
    pub fn old_path(&self) -> &Path {
        self.renamed_from.as_deref().unwrap_or(&self.path)
    }
}

impl From<&FileChange> for ChangedFile {
    fn from(change: &FileChange) -> Self {
        Self {
            path: change.path.clone(),
            renamed_from: change.renamed_from.clone(),
        }
    }
}

/// What a commit changes, and what it's called.
#[derive(Clone, Debug)]
pub struct CommitChanges {
    pub title: SharedString,
    pub description: Option<SharedString>,
    /// Each file's change sits on its `index` side, so it shows as staged: all of it is in.
    pub files: Arc<[FileChange]>,
}

/// The commits a pull request's changes are between, and where to download them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestCommits {
    /// As [`remote_key`] writes it.
    pub remote: String,
    /// The commit it's compared with, in full.
    pub base: String,
    /// Its newest commit, in full.
    pub head: String,
    /// The ref on the remote that leads to `head`, unless it moved since.
    pub head_ref: String,
}

impl PullRequestCommits {
    pub fn new(repository: &ForgeRepository, pull: &PullRequestSummary) -> Self {
        Self {
            remote: repository.remote.clone(),
            base: pull.base_commit.clone(),
            head: pull.head_commit.clone(),
            head_ref: pull.head_ref.clone(),
        }
    }
}

/// A commit's files in a folder apart from every worktree, which nothing else changes until this
/// is dropped.
#[derive(Debug)]
pub struct CheckedOut {
    pub folder: PathBuf,
    /// What keeps the folder from being used for another commit.
    pub held: Box<dyn Debug + Send + Sync>,
}

/// The files that differ between two commits.
#[derive(Clone, Debug)]
pub struct Comparison {
    /// What to read the files' versions from.
    pub source: Source,
    /// Each file's change is on its `index` side, as a commit's are.
    pub files: Vec<FileChange>,
}

/// Which of the base's commits from where the branch started a read of the changes lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Earlier {
    /// The most it lists, newest first.
    pub count: usize,
    /// Whether merge commits are among them, or only the commits they brought in.
    pub merges: bool,
}

impl Earlier {
    /// Up to `count` of them, merges included.
    pub fn up_to(count: usize) -> Self {
        Self {
            count,
            merges: true,
        }
    }
}

/// Whether Git may ask for a password, in a window a credential helper or SSH opens. Git never
/// asks on a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompts {
    Allowed,
    /// For work the user didn't ask for, which fails instead.
    Never,
}

/// A conflicted file as each branch has it, and as both started from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictSides {
    /// Missing when both branches added the file.
    pub base: Version,
    /// The branch that was checked out. Missing when it deleted the file.
    pub ours: Version,
    /// The branch coming in. Missing when it deleted the file.
    pub theirs: Version,
}

/// How a pull brings in an upstream the branch has diverged from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconcile {
    /// Merges the upstream in, with a merge commit.
    Merge,
    /// Puts the branch's own commits on top of the upstream's.
    Rebase,
}

/// How a merge or a rebase went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merged {
    Done,
    /// There was nothing to bring in.
    UpToDate,
    /// Stopped on conflicts, with the merge or the rebase left to finish.
    Conflicted,
}

/// The branch to check out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checkout {
    Existing(SharedString),
    /// Starts where the worktree is.
    New(SharedString),
    /// Starts at `start`, a local or remote branch, without tracking it.
    NewFrom {
        branch: SharedString,
        start: SharedString,
    },
    /// Starts at the remote branch `upstream`, such as `origin/release/1.9`, and tracks it.
    Track {
        branch: SharedString,
        upstream: SharedString,
    },
}

impl Checkout {
    /// The local branch checked out.
    pub fn branch(&self) -> &SharedString {
        match self {
            Self::Existing(branch)
            | Self::New(branch)
            | Self::NewFrom { branch, .. }
            | Self::Track { branch, .. } => branch,
        }
    }
}

/// What happens to a stash once it's brought back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    /// Drops it.
    Pop,
    /// Keeps it.
    Apply,
}

/// How a stash came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    Clean,
    /// With files left to resolve, and the stash kept.
    Conflicted {
        /// As [`Settling::merged`](crate::Settling::merged).
        merged: Option<SharedString>,
        /// Whether all of it came back. Git leaves out a new file where there's one already.
        whole: bool,
    },
}

/// A commit whose opposite was staged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reverted {
    pub sha: SharedString,
    /// Git's message for the commit that would take it out.
    pub message: SharedString,
    /// The tree of what was staged before.
    pub before: SharedString,
    /// The same with the revert, or [`Settling::merged`](crate::Settling::merged) when it
    /// conflicted.
    pub after: SharedString,
    pub conflicted: bool,
}

/// A stash that was popped and left conflicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popped {
    pub sha: SharedString,
    /// The tree Git merged, which tells its conflicts from any since.
    pub merged: SharedString,
}

/// A repository as Git reports it.
#[derive(Clone, Debug, Default)]
pub struct Repository {
    /// The first folder `git worktree list` gives: the main worktree, or the repository itself
    /// when it's bare.
    pub root: PathBuf,
    /// The worktrees that are checked out, the main one first.
    pub worktrees: Vec<Worktree>,
    pub branches: Vec<Branch>,
    /// The branches fetched from remotes.
    pub remote_branches: Vec<RemoteBranch>,
    pub identity: Identity,
    /// The key Tarkka keeps in the repository's own Git config once the user trusts it, kept
    /// apart from the identity since trust never follows that. A clone never copies Git config,
    /// so another repository put at the same path has none.
    pub trust_key: Option<String>,
}

impl Repository {
    /// The worktree that `path` is in, or the root when it's in none of them, comparing what
    /// `resolve` makes of each path. A linked worktree can sit inside another, so the deepest one
    /// wins.
    pub fn worktree_containing(&self, path: &Path, resolve: impl Fn(&Path) -> PathBuf) -> &Path {
        let path = resolve(path);
        self.worktrees
            .iter()
            .map(|worktree| (worktree.path.as_path(), resolve(&worktree.path)))
            .filter(|(_, resolved)| path.starts_with(resolved))
            .max_by_key(|(_, resolved)| resolved.components().count())
            .map_or(&self.root, |(worktree, _)| worktree)
    }

    /// The worktree that keeps the branch `name` from being checked out elsewhere, if any.
    pub fn checked_out(&self, name: &str) -> Option<&Path> {
        let mut worktrees = self.worktrees.iter();
        let holding = worktrees.find(|it| it.head.held().is_some_and(|held| held == name));
        holding.map(|worktree| worktree.path.as_path())
    }

    /// Where new work from the base branch `name` starts: the newest of the local branch and its
    /// copies on `remote`, the upstream's when there is one, and on `origin`, since any of them
    /// may be ahead.
    pub fn base_start(&self, name: &str, remote: Option<&str>) -> Option<SharedString> {
        let remotes = [remote.unwrap_or("origin"), "origin"];
        let local = self.branches.iter().filter(|branch| branch.name == name);
        let local = local.map(|branch| (branch.last_commit, &branch.name));
        let copies = self
            .remote_branches
            .iter()
            .filter(|branch| branch.name() == name && remotes.contains(&branch.remote()));
        let copies = copies.map(|branch| (branch.last_commit, branch.full_name()));
        local
            .chain(copies)
            .max_by_key(|(last_commit, _)| *last_commit)
            .map(|(_, name)| name.clone())
    }

    /// Where a new worktree for `branch` goes: in `parent`, or else in a folder beside the
    /// repository named after it. A `/` in the branch's name would make a folder in a folder.
    pub fn worktree_folder(&self, branch: &str, parent: Option<&Path>) -> PathBuf {
        let parent = parent.map_or_else(
            || {
                let name = self.root.file_name().unwrap_or(self.root.as_os_str());
                let mut name = name.to_os_string();
                name.push("-worktrees");
                self.root.with_file_name(name)
            },
            Path::to_path_buf,
        );
        parent.join(branch.replace('/', "-"))
    }
}

/// What tells a repository apart wherever it's cloned or moved, to find its settings by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// The id Tarkka keeps in the repository's own Git config, once it has given it one.
    pub id: Option<String>,
    /// The commits its history starts from. Empty before the first commit, and in a shallow
    /// clone, whose oldest commit isn't where the history starts.
    pub first_commits: Vec<String>,
    /// Its remotes, each as `host/path`, so a repository matches however it was cloned.
    pub remotes: Vec<String>,
}

/// `url` as `host/path`, without the scheme, user, port or `.git`, so HTTPS and SSH clones of a
/// repository read the same.
pub fn remote_key(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
        // `user@host:path`, the form `git clone` takes for SSH.
        None => url.split_once(':').unwrap_or(("", url)),
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host).to_lowercase();
    match host.is_empty() {
        true => path.to_string(),
        false => format!("{host}/{}", path.trim_start_matches('/')),
    }
}

#[cfg(test)]
mod tests;
