//! A `GitBackend` that keeps each sample worktree's files, index and HEAD in memory, starting from
//! the samples, along with the repositories' branches and stashes.

mod blame;
mod leftovers;
mod pull_requests;
mod rebase;
mod removal;
mod revert;
mod worktree;

use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::SystemTime,
};

use anyhow::{Context as _, Result, bail};
use gpui::SharedString;

use super::states::State;
use super::{BranchCommit, ProjectWorktree, changes};
use crate::{
    Base, Blame, Blamed, Branch, ChangedFile, Changes, CheckedOut, Checkout, Commit, CommitChanges,
    Comparison, ConflictSide, ConflictSides, Earlier, FileSource, FileVersions, FixtureGap,
    FolderContents, GitBackend, GitProblem, Head, InProgress, LeftBy, Loss, Merged, Popped,
    Prompts, PullRequestCommits, Rebasing, Reconcile, RemoteBranch, Repository, Restore, Restored,
    Reverted, Source, Stash, TomlFile, Tracking, Trust, Unmerged, Upstream, Version, Worktree,
    WorktreeFiles, clock, git_order,
};
pub(super) use rebase::BeforeRebase;
pub(super) use worktree::{ConflictStages, Described, FakeWorktree, Recorded, SetAside, set};
pub use worktree::{Tree, line_counts};

/// The tarkka sample's `.tarkka/project.toml`. The other samples have none.
pub(crate) const SAMPLE_PROJECT_FILE: &str = r#"[[run]]
name = "tarkka"
command = "cargo run"

[[run]]
name = "demo"
command = "cargo run -p tarkka --features demo -- --size 1280x800"

[[run]]
name = "mocks"
command = "cargo mocks"
"#;

pub(super) const SAMPLE_THEME_FILE: &str = ".tarkka/themes/team-dusk.toml";

/// A theme the tarkka sample shares, in `SAMPLE_THEME_FILE`.
pub const SAMPLE_PROJECT_THEME: &str = r##"# The team's theme, shared in the repository.
extends = "tarkka-dark"

[palette]
gray_1 = "#11131a"
gray_2 = "#161925"
gray_3 = "#1d2130"
blue = "#7aa2f7"
purple = "#bb9af7"
"##;

#[derive(Debug)]
pub struct FakeGit {
    /// The samples, with the branches created and checked out since.
    repositories: Mutex<Vec<Repository>>,
    /// Each worktree's files, index and HEAD, by its path.
    worktrees: Mutex<HashMap<PathBuf, FakeWorktree>>,
    /// Each repository's stashes by its root, newest first, with the files each set aside.
    stashes: Mutex<HashMap<PathBuf, Vec<MadeStash>>>,
    /// How many shas commits and stashes have been given, so no two share one.
    shas_made: AtomicUsize,
    /// Project ids kept in each repository's Git config, by its root.
    project_ids: Mutex<HashMap<PathBuf, String>>,
    /// Trust keys kept in each repository's Git config over the sample's, by its root. `None` is a
    /// config with none, as another repository put at the same path has.
    trust_keys: Mutex<HashMap<PathBuf, Option<String>>>,
    /// The read that fails, as Git does in a broken repository, if any.
    failing: Mutex<Option<FailingRead>>,
    /// The write Git refuses, as a remote that's ahead refuses a push, if any.
    refusing: Mutex<Option<RefusedWrite>>,
    /// The trust each worktree's changes, and each file's versions by its path, were last read
    /// with.
    read_with: Mutex<HashMap<(PathBuf, Option<PathBuf>), Trust>>,
    /// The reads and fetches made as trusted in a repository [`Self::replace`] put there.
    wrongly_trusted: Mutex<Vec<&'static str>>,
    reached_remote: Mutex<Vec<RemoteCall>>,
    /// Symlinks, by path, and where each leads.
    links: Mutex<HashMap<PathBuf, PathBuf>>,
    /// What each branch's base lacks of it, apart from its worktree's commits.
    lacked: Mutex<removal::Lacked>,
    offered: Mutex<Vec<pull_requests::Offered>>,
    /// The folders [`GitBackend::check_out_apart`] gave out that are still held.
    apart: pull_requests::Apart,
}

/// A call to [`FakeGit`] that talks to a remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteCall {
    Fetch(Prompts),
    /// Downloading a pull request's commits.
    PullRequest,
    Pull,
    Push,
}

/// A write that [`FakeGit`] can refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedWrite {
    /// As when the remote wants a password Git may not ask for.
    Fetch,
    /// Downloading a pull request's commits, for the same reason.
    PullRequest,
    Push,
    /// Committing, as when a hook fails.
    Commit,
    Stash,
    /// Keeping a trust key, as on a read-only mount.
    TrustKey,
    /// Deleting a file, as when another Git holds the index's lock.
    Delete,
    /// Saving a file's text, as to a full disk.
    Save,
}

/// A stash made in a worktree, with the files it set aside.
#[derive(Debug)]
struct MadeStash {
    stash: Stash,
    files: Vec<SetAside>,
}

/// A read that [`FakeGit`] can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailingRead {
    /// Every worktree's changes.
    Changes,
    /// Both versions of every file.
    Versions,
    /// The list of every worktree's files.
    Files,
    /// Every commit that's read by itself.
    Commit,
    /// The paths that several commits change.
    ChangedPaths,
    /// Which commit each line of every file is from.
    Blame,
    /// Every commit up to HEAD.
    History,
    /// All of them, since there's no Git to ask.
    NoGit,
}

impl Default for FakeGit {
    fn default() -> Self {
        Self::with_samples(true)
    }
}

impl FakeGit {
    /// Adds `more` to what merging [`super::WORK_SETUP`] brings into the worktree at
    /// `root`.
    pub fn bring_in(&self, root: &Path, more: Vec<super::Incoming>) {
        self.in_worktree(root, |state| {
            let (branch, mut files) = state.incoming.take().context("nothing to merge")?;
            files.extend(more);
            state.start_behind(&branch, files);
            Ok(())
        })
        .expect("a sample worktree");
    }

    /// Has the worktree at `root` follow `upstream`, which has a commit it lacks, so pulling brings
    /// in what merging that branch does.
    pub fn fall_behind(&self, root: &Path, upstream: &str) {
        self.in_worktree(root, |state| {
            state.upstream = Some(Upstream {
                remote: upstream.to_owned().into(),
                behind: 1,
            });
            Ok(())
        })
        .expect("a sample worktree");
    }

    /// Switches the dotfiles at `root` to [`super::WORK_SETUP`], with nothing uncommitted and main as
    /// its upstream. The branch has `commits` main lacks, and main has changes of its own, so
    /// pulling to rebase stops at the commits that conflict with those.
    pub fn diverge(&self, root: &Path, commits: Vec<BranchCommit>) {
        self.in_worktree(root, |state| {
            state.diverge("main", commits);
            Ok(())
        })
        .expect("a sample worktree");
        let checkout = Checkout::Existing(super::WORK_SETUP.into());
        self.check_out(root, Trust::Trusted, &checkout)
            .expect("nothing is uncommitted there");
    }

    /// Takes the file at `path` off the disk and leaves the index alone, as another program does.
    pub fn lose_file(&self, root: &Path, path: &str) {
        self.in_worktree(root, |state| Ok(state.disk.remove(Path::new(path))))
            .expect("a sample worktree");
    }

    /// Leaves out the folder at `path` from now on, as a line added to `.gitignore` does.
    pub fn ignore_folder(&self, root: &Path, path: &str) {
        self.in_worktree(root, |state| {
            state.ignored_folders.push(path.into());
            Ok(())
        })
        .expect("a sample worktree");
    }

    /// Changes an image in the worktree at `root`, which has no lines to show.
    pub fn change_image(&self, root: &Path) {
        self.in_worktree(root, |state| {
            let image = PathBuf::from("assets/icon.png");
            let empty = Version::Text(String::new());
            state.head.insert(image.clone(), empty.clone());
            state.index.insert(image.clone(), empty);
            state.disk.insert(image, Version::Binary([0].into()));
            Ok(())
        })
        .expect("a sample repository");
    }

    /// The sample repositories with nothing changed in any of them.
    pub fn clean() -> Self {
        Self::with_samples(false)
    }

    /// The sample repositories, where `read` fails until [`Self::fail`] says otherwise.
    pub fn failing(read: FailingRead) -> Self {
        Self {
            failing: Mutex::new(Some(read)),
            ..Self::default()
        }
    }

    /// The sample repositories, with tarkka's newest stash just popped onto a conflict.
    pub fn with_stash_popped() -> Self {
        let git = Self::default();
        let popped = git.in_worktree(Path::new(super::TARKKA_ROOT), |state| {
            changes::pop_conflicting_stash(state);
            state.leave_conflicts(LeftBy::Stash);
            Ok(())
        });
        popped.expect("a sample worktree");
        git
    }

    /// The sample repositories with `repository` in place of the first, which has `worktrees` by
    /// their folders.
    pub fn with_first(
        repository: Repository,
        worktrees: HashMap<PathBuf, ProjectWorktree>,
    ) -> Self {
        let git = Self::default();
        git.repositories.lock().expect("not poisoned")[0] = repository;
        let states = worktrees.into_iter().map(|(path, it)| (path, it.state()));
        git.worktrees.lock().expect("not poisoned").extend(states);
        git
    }

    pub(super) fn first(&self) -> Repository {
        self.repositories.lock().expect("not poisoned")[0].clone()
    }

    /// The sample repositories, each main worktree with its sample changes when `changed` says so.
    fn with_samples(changed: bool) -> Self {
        let repositories: Vec<_> = super::repositories()
            .into_iter()
            .map(|(repository, _)| repository)
            .collect();
        let worktrees = repositories
            .iter()
            .flat_map(|repository| &repository.worktrees)
            .map(|worktree| {
                let path = worktree.path.clone();
                let state = changes::worktree(&path, changed).unwrap_or_default();
                (path, state)
            })
            .collect();
        Self {
            repositories: Mutex::new(repositories),
            worktrees: Mutex::new(worktrees),
            stashes: Mutex::default(),
            shas_made: AtomicUsize::default(),
            project_ids: Mutex::default(),
            trust_keys: Mutex::default(),
            failing: Mutex::default(),
            refusing: Mutex::default(),
            read_with: Mutex::default(),
            wrongly_trusted: Mutex::default(),
            reached_remote: Mutex::default(),
            links: Mutex::default(),
            lacked: Mutex::new(removal::sample_lacked()),
            offered: Mutex::default(),
            apart: pull_requests::Apart::default(),
        }
    }

    /// Fails `read` from now on, or no read with `None`.
    pub fn fail(&self, read: Option<FailingRead>) {
        *self.failing.lock().expect("not poisoned") = read;
    }

    /// Puts another repository at `root`, as cloning into a folder the sample was deleted from
    /// does: same path and history, but a Git config without the sample's trust key.
    pub fn replace(&self, root: &Path) {
        self.trust_keys
            .lock()
            .expect("not poisoned")
            .insert(root.to_path_buf(), None);
    }

    /// Makes a symlink at `link` to the worktree at `worktree`. Only opening goes through it, so
    /// a model that keeps using the link's path after that fails.
    pub fn link(&self, link: &Path, worktree: &Path) {
        let mut links = self.links.lock().expect("not poisoned");
        links.insert(link.to_path_buf(), worktree.to_path_buf());
    }

    fn follow_link(&self, path: &Path) -> PathBuf {
        let links = self.links.lock().expect("not poisoned");
        links.get(path).map_or(path, PathBuf::as_path).to_path_buf()
    }

    /// Refuses `write` from now on, or no write with `None`.
    pub fn refuse_writes(&self, write: Option<RefusedWrite>) {
        *self.refusing.lock().expect("not poisoned") = write;
    }

    /// Fails as Git does when `write` is the one refused.
    fn refuse_write(&self, write: RefusedWrite, worktree: &Path) -> Result<()> {
        if *self.refusing.lock().expect("not poisoned") != Some(write) {
            return Ok(());
        }
        let worktree = worktree.display();
        match write {
            RefusedWrite::Fetch => bail!(
                "`git fetch --quiet` failed in {worktree}: fatal: could not read Username for \
                 'https://github.com': terminal prompts disabled"
            ),
            RefusedWrite::PullRequest => bail!(
                "fatal: could not read Username for 'https://github.com': terminal prompts disabled"
            ),
            RefusedWrite::Push => {
                bail!(
                    "`git push --porcelain` failed in {worktree}: \
                     ! [rejected] main -> main (fetch first)"
                )
            }
            RefusedWrite::Commit => {
                bail!("`git commit --quiet` failed in {worktree}: the pre-commit hook failed")
            }
            RefusedWrite::Stash => bail!(
                "`git stash push --include-untracked` failed in {worktree}: \
                 error: could not write index"
            ),
            RefusedWrite::TrustKey => bail!(
                "`git config --local tarkka.trust` failed in {worktree}: \
                 error: could not lock config file .git/config: Read-only file system"
            ),
            RefusedWrite::Delete => bail!(
                "`git rm --quiet --force` failed in {worktree}: \
                 fatal: Unable to create '.git/index.lock': File exists."
            ),
            RefusedWrite::Save => bail!("couldn't write in {worktree}: No space left on device"),
        }
    }

    /// Each fetch, pull and push so far, in the order they ran.
    pub fn reached_remote(&self) -> Vec<RemoteCall> {
        self.reached_remote.lock().expect("not poisoned").clone()
    }

    fn reach_remote(&self, call: RemoteCall) {
        self.reached_remote.lock().expect("not poisoned").push(call);
    }

    /// Every read and fetch so far that ran as trusted in a repository [`Self::replace`] put in a
    /// trusted one's place, where Git could have run what its config names.
    pub fn wrongly_trusted(&self) -> Vec<&'static str> {
        self.wrongly_trusted.lock().expect("not poisoned").clone()
    }

    fn note_trust(&self, call: &'static str, path: &Path, trust: Trust) -> Result<()> {
        let root = self.sample(path)?.root;
        let replaced = self.trust_keys.lock().expect("not poisoned").get(&root) == Some(&None);
        if replaced && trust == Trust::Trusted {
            let mut wrongly_trusted = self.wrongly_trusted.lock().expect("not poisoned");
            wrongly_trusted.push(call);
        }
        Ok(())
    }

    /// The trust the changes in `worktree` were last read with, or the versions of `file`.
    pub fn read_with(&self, worktree: &Path, file: Option<&Path>) -> Option<Trust> {
        let read = (worktree.to_path_buf(), file.map(Path::to_path_buf));
        self.read_with
            .lock()
            .expect("not poisoned")
            .get(&read)
            .copied()
    }

    fn note_read(&self, worktree: &Path, file: Option<&Path>, trust: Trust) {
        let read = (worktree.to_path_buf(), file.map(Path::to_path_buf));
        self.read_with
            .lock()
            .expect("not poisoned")
            .insert(read, trust);
    }

    fn file_versions(
        &self,
        worktree: &Path,
        trust: Trust,
        source: &Source,
        file: &ChangedFile,
    ) -> Result<FileVersions> {
        self.note_read(worktree, Some(&file.path), trust);
        let revision = match source {
            Source::Commit(sha) => sha.as_ref(),
            Source::Between { to, .. } => to.as_ref(),
            Source::Uncommitted => "HEAD",
            Source::Supplied { file, .. } => bail!("{} isn't in the repository", file.name),
        };
        let show = format!("show {revision}:{}", file.path.display());
        self.refuse(FailingRead::Versions, worktree, &show)?;
        if let Source::Between { from, to } = source {
            return self.versions_between(from, to, file);
        }
        let from = file.old_path();
        let editor_sample = changes::editor_sample(worktree, &file.path);
        let versions = self.in_worktree(worktree, |state| {
            let Some((old, new)) = editor_sample else {
                return Ok(state.versions(source, file));
            };
            let Some((old_origin, new_origin)) = state.origins(source) else {
                return Ok(None);
            };
            let mut versions = FileVersions {
                old,
                new,
                old_source: FileSource {
                    path: from.to_path_buf(),
                    origin: old_origin,
                },
                new_source: FileSource {
                    path: file.path.clone(),
                    origin: new_origin,
                },
            };
            if let (Source::Uncommitted, Some(saved)) = (source, state.disk.get(&file.path)) {
                versions.new = saved.clone();
            }
            Ok(Some(versions))
        })?;
        versions.ok_or_else(|| {
            FixtureGap(format!("{} has no sample versions", file.path.display())).into()
        })
    }

    /// Fails as Git does when `read` is the one failing.
    fn refuse(&self, read: FailingRead, worktree: &Path, command: &str) -> Result<()> {
        let failing = *self.failing.lock().expect("not poisoned");
        if failing == Some(FailingRead::NoGit) {
            return Err(GitProblem::Missing.into());
        }
        if failing == Some(read) {
            bail!(
                "`git {command}` failed in {}: fatal: unable to read tree \
                 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
                worktree.display()
            );
        }
        Ok(())
    }

    /// Makes the commit the rebase in the worktree at `root` stopped on, as Git has done partway
    /// through going on with it.
    pub fn make_stopped_commit(&self, root: &Path) {
        self.in_worktree(root, FakeWorktree::commit_stopped)
            .expect("a sample worktree");
    }

    /// Ends what's in progress in the worktree at `root` and leaves its conflicts, as `left_by`
    /// does.
    pub fn leave_only_conflicts(&self, root: &Path, left_by: LeftBy) {
        self.in_worktree(root, |state| {
            state.leave_conflicts(left_by);
            Ok(())
        })
        .expect("a sample worktree");
    }

    /// Puts the worktree at `root` back as its newest commit has it, as another program can.
    pub fn put_back(&self, root: &Path) {
        self.in_worktree(root, |state| {
            state.put_back();
            Ok(())
        })
        .expect("a sample worktree");
    }

    /// Leaves the worktree at `worktree` partway through `rebasing`, as a pull that rebases and
    /// stops on a conflict does. Its files stay as they are, conflicted ones too.
    pub fn start_rebase(&self, worktree: &Path, rebasing: Rebasing) {
        let started = self.in_worktree(worktree, |state| {
            state.start_rebase(state.before_rebase(), rebasing);
            Ok(())
        });
        started.expect("a sample worktree");
    }

    /// Runs `run` on the files, index and HEAD of the worktree at `path`.
    fn in_worktree<T>(
        &self,
        path: &Path,
        run: impl FnOnce(&mut FakeWorktree) -> Result<T>,
    ) -> Result<T> {
        let mut worktrees = self.worktrees.lock().expect("not poisoned");
        let state = worktrees.get_mut(path).ok_or_else(|| {
            FixtureGap(format!("{} is not in a sample repository", path.display()))
        })?;
        run(state)
    }

    /// The sample repository with a worktree at `path`, with the project id kept in its config.
    fn sample(&self, path: &Path) -> Result<Repository> {
        let mut repository = self
            .repositories
            .lock()
            .expect("not poisoned")
            .iter()
            .find(|repository| {
                repository
                    .worktrees
                    .iter()
                    .any(|worktree| worktree.path == path)
            })
            .cloned()
            .ok_or_else(|| {
                FixtureGap(format!("{} is not in a sample repository", path.display()))
            })?;
        repository.identity.id = self
            .project_ids
            .lock()
            .unwrap()
            .get(&repository.root)
            .cloned();
        if let Some(key) = self.trust_keys.lock().unwrap().get(&repository.root) {
            repository.trust_key = key.clone();
        }
        let states = self.worktrees.lock().expect("not poisoned");
        for worktree in &mut repository.worktrees {
            if let Some(state) = states.get(&worktree.path) {
                worktree.head = state.head_now(&worktree.head);
            }
        }
        Ok(repository)
    }

    /// Adds a repository at `path` with nothing in it, its worktree on `branch` as of `when`,
    /// with `branches` and `remote_branches`, unless a sample is there already.
    fn make(
        &self,
        path: &Path,
        branch: SharedString,
        when: SystemTime,
        branches: Vec<Branch>,
        remote_branches: Vec<RemoteBranch>,
    ) -> Result<()> {
        let mut repositories = self.repositories.lock().expect("not poisoned");
        let taken = repositories.iter().any(|repository| {
            repository.root.starts_with(path)
                || repository
                    .worktrees
                    .iter()
                    .any(|it| it.path.starts_with(path))
        });
        if taken {
            bail!("{} already has files in it", path.display());
        }
        repositories.push(Repository {
            root: path.to_path_buf(),
            worktrees: vec![Worktree {
                path: path.to_path_buf(),
                head: Head::Branch(branch),
                last_change: when,
                uncommitted: 0,
                commits_only_here: 0,
            }],
            branches,
            remote_branches,
            identity: Default::default(),
            trust_key: None,
        });
        self.add_empty(path);
        Ok(())
    }

    /// Whether `folder` is one of `repository`'s worktrees, or a folder in one with files in it.
    fn has_files(&self, repository: &Repository, folder: &Path) -> bool {
        let worktrees = self.worktrees.lock().expect("not poisoned");
        repository.worktrees.iter().any(|worktree| {
            let Ok(inside) = folder.strip_prefix(&worktree.path) else {
                return false;
            };
            let state = worktrees.get(&worktree.path);
            let mut files = state.into_iter().flat_map(|state| state.disk.keys());
            inside.as_os_str().is_empty() || files.any(|file| file.starts_with(inside))
        })
    }

    /// A repository at `~/code/states` with its worktree in `state`, as the table of states has
    /// it, with branches `main` and `side`.
    pub fn in_state(state: State) -> (Self, PathBuf) {
        let git = Self::clean();
        let root = PathBuf::from("~/code/states");
        let branch = |name: &str| Branch {
            name: name.to_owned().into(),
            last_commit: SystemTime::UNIX_EPOCH,
            upstream: None,
        };
        let branches = vec![branch("main"), branch("side")];
        let when = SystemTime::UNIX_EPOCH;
        git.make(&root, "main".into(), when, branches, Vec::new())
            .expect("nothing is at the path");
        if state == State::Detached {
            let mut repositories = git.repositories.lock().expect("not poisoned");
            let made = repositories.last_mut().expect("the repository was made");
            made.worktrees[0].head = Head::Detached("0000000".into());
        }
        let (worktree, stashes) = state.seed();
        git.worktrees
            .lock()
            .expect("not poisoned")
            .insert(root.clone(), worktree);
        let stashes = stashes.into_iter().map(|(message, files)| MadeStash {
            stash: Stash {
                sha: git.new_sha("57a5"),
                branch: Some("main".into()),
                message: message.into(),
                made: when,
            },
            files,
        });
        let stashes = stashes.collect();
        git.stashes
            .lock()
            .expect("not poisoned")
            .insert(root.clone(), stashes);
        (git, root)
    }

    /// Keeps a worktree at `path` with no files and no commits.
    fn add_empty(&self, path: &Path) {
        let mut worktrees = self.worktrees.lock().expect("not poisoned");
        worktrees.insert(path.to_path_buf(), FakeWorktree::default());
    }

    /// A sha no commit or stash has had, starting with `prefix`.
    fn new_sha(&self, prefix: &str) -> SharedString {
        let made = self.shas_made.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}{made:03x}{:033x}", 0).into()
    }

    /// Lists `files` set aside in `worktree` as its repository's newest stash, and returns its
    /// sha.
    fn keep_stash(
        &self,
        worktree: &Path,
        message: &str,
        files: Vec<SetAside>,
    ) -> Result<SharedString> {
        let repository = self.sample(worktree)?;
        let branch = repository.worktrees.iter().find(|it| it.path == worktree);
        let stash = Stash {
            sha: self.new_sha("57a5"),
            branch: branch.and_then(|it| it.head.branch().cloned()),
            message: message.to_owned().into(),
            made: crate::clock::now(),
        };
        let sha = stash.sha.clone();
        self.stashes
            .lock()
            .expect("not poisoned")
            .entry(repository.root)
            .or_default()
            .insert(0, MadeStash { stash, files });
        Ok(sha)
    }

    /// Refuses as Git does, saying why it's `refused`, unless the worktree's changes say it
    /// `allows` this.
    fn refuse_unless(
        &self,
        worktree: &Path,
        allows: fn(&Changes) -> bool,
        refused: &str,
    ) -> Result<()> {
        if !self.in_worktree(worktree, |state| {
            Ok(allows(&state.changes(Earlier::up_to(0))))
        })? {
            bail!("{refused}");
        }
        Ok(())
    }
}

impl GitBackend for FakeGit {
    fn problem(&self) -> Option<GitProblem> {
        let failing = *self.failing.lock().expect("not poisoned");
        (failing == Some(FailingRead::NoGit)).then_some(GitProblem::Missing)
    }

    /// A checked-out branch compares with its upstream as its worktree's changes say, and each
    /// worktree counts the uncommitted files its changes list. A detached head's commits are on
    /// no branch.
    fn repository(&self, path: &Path, trust: Trust) -> Result<Repository> {
        let path = self.follow_link(path);
        self.note_trust("repository", &path, trust)?;
        let mut repository = self.sample(&path)?;
        let states = self.worktrees.lock().expect("not poisoned");
        for worktree in &mut repository.worktrees {
            let Some(state) = states.get(&worktree.path) else {
                continue;
            };
            worktree.uncommitted = state.changes(Earlier::up_to(0)).uncommitted.len();
            if worktree.head.held().is_none() {
                worktree.commits_only_here = state.commits.len();
            }
            let mut branches = repository.branches.iter_mut();
            let name = worktree.head.branch();
            if let Some(branch) = branches.find(|it| Some(&it.name) == name) {
                branch.upstream = state.tracking();
            }
        }
        Ok(repository)
    }

    fn worktree_at(&self, repository: &Repository, path: &Path) -> PathBuf {
        let resolve = |path: &Path| self.follow_link(path);
        repository.worktree_containing(path, resolve).to_path_buf()
    }

    fn set_project_id(&self, path: &Path, _trust: Trust, id: &str) -> Result<()> {
        let root = self.sample(path)?.root;
        self.project_ids.lock().unwrap().insert(root, id.into());
        Ok(())
    }

    fn make_trust_key(&self, path: &Path, _trust: Trust) -> Result<String> {
        let repository = self.sample(path)?;
        if let Some(key) = repository.trust_key {
            return Ok(key);
        }
        self.refuse_write(RefusedWrite::TrustKey, &repository.root)?;
        let key = format!("trust key made for {}", repository.root.display());
        self.trust_keys
            .lock()
            .unwrap()
            .insert(repository.root, Some(key.clone()));
        Ok(key)
    }

    fn trust_key(&self, path: &Path) -> Option<String> {
        self.sample(path).ok()?.trust_key
    }

    /// A named base the repository has a branch for only changes the base's name, since each
    /// sample has one history.
    fn changes(
        &self,
        worktree: &Path,
        trust: Trust,
        earlier: Earlier,
        base: Option<&str>,
    ) -> Result<Changes> {
        let repository = self.sample(worktree)?;
        self.note_trust("changes", worktree, trust)?;
        self.note_read(worktree, None, trust);
        self.refuse(FailingRead::Changes, worktree, "status --porcelain=v2 -z")?;
        let mut changes = self.in_worktree(worktree, |state| Ok(state.changes(earlier)))?;
        let known = base.filter(|name| {
            let branches = repository.branches.iter();
            branches
                .map(|branch| &branch.name)
                .any(|branch| branch == name)
        });
        changes.unknown_base = base.filter(|_| known.is_none()).map(Into::into);
        if let Some(name) = known
            && changes.base.is_some()
        {
            let checked_out = repository
                .worktrees
                .iter()
                .find(|checkout| checkout.path == worktree)
                .and_then(|checkout| checkout.head.branch());
            changes.base = checked_out.is_none_or(|it| it != name).then(|| Base {
                branch: name.into(),
                named: true,
            });
        }
        changes.stashes = (self.stashes.lock().expect("not poisoned"))
            .get(&repository.root)
            .into_iter()
            .flatten()
            .map(|made| made.stash.clone())
            .collect();
        Ok(changes)
    }

    fn versions(
        &self,
        worktree: &Path,
        trust: Trust,
        source: &Source,
        files: &[ChangedFile],
    ) -> Result<Vec<Result<FileVersions>>> {
        self.note_trust("versions", worktree, trust)?;
        let read = files.iter();
        Ok(read
            .map(|file| self.file_versions(worktree, trust, source, file))
            .collect())
    }

    fn history(&self, worktree: &Path, trust: Trust) -> Result<Vec<Commit>> {
        self.note_trust("history", worktree, trust)?;
        self.refuse(FailingRead::History, worktree, "log HEAD")?;
        self.in_worktree(worktree, |state| {
            let all = state.commits.iter().chain(&state.earlier);
            let pushed = all.map(|it| Commit {
                pushed: true,
                ..it.commit.clone()
            });
            Ok(pushed.collect())
        })
    }

    fn commit_changes(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<CommitChanges> {
        self.note_trust("commit_changes", worktree, trust)?;
        self.refuse(FailingRead::Commit, worktree, &format!("log {sha}"))?;
        self.in_worktree(worktree, |state| {
            let commit = state.known_commit(sha);
            let commit = commit.with_context(|| format!("bad object {sha}"))?;
            Ok(CommitChanges {
                title: commit.commit.title.clone(),
                description: commit.commit.description.clone(),
                files: commit.files.as_slice().into(),
            })
        })
    }

    fn changed_paths(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &[&str],
    ) -> Result<HashSet<PathBuf>> {
        self.note_trust("changed_paths", worktree, trust)?;
        self.refuse(FailingRead::ChangedPaths, worktree, "log --name-only")?;
        self.in_worktree(worktree, |state| {
            let mut paths = HashSet::new();
            for sha in commits {
                let commit = state.known_commit(sha);
                let commit = commit.with_context(|| format!("bad object {sha}"))?;
                paths.extend(commit.files.iter().map(|file| file.path.clone()));
            }
            Ok(paths)
        })
    }

    fn blame(&self, worktree: &Path, trust: Trust, file: &Blamed) -> Result<Blame> {
        self.note_trust("blame", worktree, trust)?;
        let path = file.path.display();
        self.refuse(FailingRead::Blame, worktree, &format!("blame {path}"))?;
        let sample = changes::editor_sample(worktree, &file.path).map(|(old, _)| old);
        self.in_worktree(worktree, |state| {
            let blame = state.blame(file, sample.as_ref());
            blame.with_context(|| format!("no such path '{path}' in {}", file.commit))
        })
    }

    fn check_out_apart(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        folder: &Path,
    ) -> Result<CheckedOut> {
        self.note_trust("check_out_apart", worktree, trust)?;
        self.hold_apart(worktree, trust, sha, folder)
    }

    fn pull_request_changes(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &PullRequestCommits,
    ) -> Result<Comparison> {
        self.note_trust("pull_request_changes", worktree, trust)?;
        self.compare(worktree, trust, commits)
    }

    fn conflict_sides(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<ConflictSides> {
        self.note_trust("conflict_sides", worktree, trust)?;
        self.note_read(worktree, Some(path), trust);
        self.in_worktree(worktree, |state| {
            let left = state.conflicts.get(path);
            let kept = left.or_else(|| state.settled.get(path));
            let Some(ConflictStages { base, theirs, .. }) = kept else {
                bail!("{} has no conflict in the index", path.display());
            };
            let ours = state.head.get(path).cloned();
            Ok(ConflictSides {
                base: base.clone(),
                ours: ours.unwrap_or(Version::Missing),
                theirs: theirs.clone(),
            })
        })
    }

    fn reopen_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.reopen_conflict(path))
    }

    fn restart_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.restart_conflict(path))
    }

    fn take_side(
        &self,
        worktree: &Path,
        trust: Trust,
        path: &Path,
        side: ConflictSide,
    ) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.take_side(path, side))
    }

    fn files(&self, worktree: &Path, trust: Trust) -> Result<WorktreeFiles> {
        self.note_trust("files", worktree, trust)?;
        // Without a Git, the changes alone say so, or a mock of that would show the notice twice.
        if *self.failing.lock().expect("not poisoned") == Some(FailingRead::Files) {
            self.refuse(FailingRead::Files, worktree, "ls-files")?;
        }
        self.in_worktree(worktree, |state| {
            let mut files: Vec<_> = state.unignored().into_keys().collect();
            files.sort_by(|a, b| git_order(a).cmp(git_order(b)));
            Ok(WorktreeFiles {
                files,
                ignored_files: Vec::new(),
                ignored_folders: state.ignored_folders.clone(),
            })
        })
    }

    fn read_folder(&self, worktree: &Path, path: &Path) -> Result<FolderContents> {
        self.in_worktree(worktree, |state| state.read_folder(path))
    }

    fn read_file(&self, worktree: &Path, path: &Path) -> Result<Version> {
        let editor_sample = changes::editor_sample(worktree, path).map(|(_, new)| new);
        self.in_worktree(worktree, |state| {
            let on_disk = state.disk.get(path).cloned();
            Ok(on_disk.or(editor_sample).unwrap_or(Version::Missing))
        })
    }

    fn linked_file(&self, worktree: &Path, path: &Path) -> Result<PathBuf> {
        anyhow::ensure!(!path.starts_with(".."), "It's outside the project");
        let is_git = |part: &OsStr| part.eq_ignore_ascii_case(".git");
        anyhow::ensure!(!path.iter().any(is_git), "It's in Git's own folder");
        anyhow::ensure!(
            self.read_file(worktree, path)? != Version::Missing,
            "It doesn't exist"
        );
        Ok(path.to_path_buf())
    }

    fn read_linked(&self, worktree: &Path, path: &Path, most: u64) -> Result<Vec<u8>> {
        let file = self.read_file(worktree, &self.linked_file(worktree, path)?)?;
        let bytes = file.bytes().unwrap_or_default();
        anyhow::ensure!(bytes.len() as u64 <= most, "It's too large");
        Ok(bytes.to_vec())
    }

    fn toml_files(&self, worktree: &Path, folder: &Path) -> Result<Vec<TomlFile>> {
        self.in_worktree(worktree, |state| {
            let in_folder = state
                .disk
                .iter()
                .filter(|(path, _)| path.parent() == Some(folder));
            let toml = in_folder.filter_map(|(path, version)| {
                let Version::Text(text) = version else {
                    return None;
                };
                let name = path.file_name()?.to_str()?.strip_suffix(".toml")?;
                Some(TomlFile::new(name, text))
            });
            let mut toml: Vec<_> = toml.collect();
            toml.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(toml)
        })
    }

    fn write_file(&self, worktree: &Path, path: &Path, contents: &[u8]) -> Result<()> {
        self.refuse_write(RefusedWrite::Save, worktree)?;
        self.in_worktree(worktree, |state| {
            state
                .disk
                .insert(path.to_path_buf(), Version::from_bytes(contents.to_vec()));
            Ok(())
        })
    }

    fn create_file(&self, worktree: &Path, path: &Path) -> Result<()> {
        self.in_worktree(worktree, |state| state.create(path))
    }

    fn set_staged(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        staged: bool,
    ) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.set_staged(paths, staged))
    }

    fn delete_file(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        trust.allow_write()?;
        self.refuse_write(RefusedWrite::Delete, worktree)?;
        self.in_worktree(worktree, |state| {
            state.delete(path);
            Ok(())
        })
    }

    fn commit(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()> {
        trust.allow_write()?;
        self.refuse_write(RefusedWrite::Commit, worktree)?;
        let sha = self.new_sha("fa4e");
        self.in_worktree(worktree, |state| state.commit(sha, message))
    }

    fn amend(&self, worktree: &Path, trust: Trust, message: &str) -> Result<String> {
        trust.allow_write()?;
        let sha = self.new_sha("a3e4");
        let replaced = self.in_worktree(worktree, |state| state.amend(sha, message))?;
        Ok(replaced.to_string())
    }

    fn undo_amend(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.undo_amend(sha))
    }

    fn undo_commit(&self, worktree: &Path, trust: Trust) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, FakeWorktree::undo_commit)
    }

    fn revert(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<Reverted> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.revert(sha))
    }

    fn undo_revert(&self, worktree: &Path, trust: Trust, reverted: &Reverted) -> Result<()> {
        trust.allow_write()?;
        self.in_worktree(worktree, |state| state.undo_revert(reverted))
    }

    /// The samples' remotes have nothing new.
    fn fetch(&self, worktree: &Path, trust: Trust, prompts: Prompts) -> Result<bool> {
        self.note_trust("fetch", worktree, trust)?;
        trust.allow_write()?;
        self.reach_remote(RemoteCall::Fetch(prompts));
        self.refuse_write(RefusedWrite::Fetch, worktree)?;
        self.sample(worktree).map(|_| false)
    }

    fn pull(&self, worktree: &Path, trust: Trust) -> Result<bool> {
        trust.allow_write()?;
        self.reach_remote(RemoteCall::Pull);
        self.refuse_unless(
            worktree,
            Changes::can_merge,
            "a merge or a conflict is left to finish",
        )?;
        self.in_worktree(worktree, |state| {
            let Some(upstream) = &mut state.upstream else {
                bail!("the branch has no upstream to pull from");
            };
            Ok(std::mem::take(&mut upstream.behind) > 0)
        })
    }

    fn pull_with(&self, worktree: &Path, trust: Trust, how: Reconcile) -> Result<Merged> {
        trust.allow_write()?;
        self.reach_remote(RemoteCall::Pull);
        let (allows, refused): (fn(&Changes) -> bool, _) = match how {
            Reconcile::Merge => (
                Changes::can_merge,
                "a merge or a conflict is left to finish",
            ),
            Reconcile::Rebase => (
                Changes::can_rebase,
                "cannot pull with rebase: You have unstaged changes.",
            ),
        };
        self.refuse_unless(worktree, allows, refused)?;
        self.in_worktree(worktree, |state| {
            let Some(upstream) = &mut state.upstream else {
                bail!("the branch has no upstream to pull from");
            };
            let behind = std::mem::take(&mut upstream.behind);
            let branch = upstream.remote.clone();
            let merged = match how {
                Reconcile::Merge => state.merge(&branch),
                Reconcile::Rebase => state.rebase(),
            };
            merged.map(|merged| match merged {
                Merged::UpToDate if behind > 0 => Merged::Done,
                merged => merged,
            })
        })
    }

    fn continue_rebase(&self, worktree: &Path, trust: Trust) -> Result<Merged> {
        trust.allow_write()?;
        let refused = "no rebase to continue, or a conflict is left to resolve";
        self.refuse_unless(worktree, Changes::can_continue_rebase, refused)?;
        self.in_worktree(worktree, |state| state.continue_rebase())
    }

    fn abort_rebase(&self, worktree: &Path, trust: Trust) -> Result<()> {
        trust.allow_write()?;
        let refused = "no rebase in progress";
        self.refuse_unless(worktree, Changes::can_abort_rebase, refused)?;
        self.in_worktree(worktree, |state| {
            state.abort_rebase();
            Ok(())
        })
    }

    fn push(&self, worktree: &Path, trust: Trust) -> Result<bool> {
        trust.allow_write()?;
        self.reach_remote(RemoteCall::Push);
        self.refuse_write(RefusedWrite::Push, worktree)?;
        self.in_worktree(worktree, |state| {
            let mut sent = state.upstream.is_none();
            for recorded in &mut state.commits {
                sent |= !std::mem::replace(&mut recorded.commit.pushed, true);
            }
            state.upstream.get_or_insert(Upstream {
                remote: "origin".into(),
                behind: 0,
            });
            Ok(sent)
        })
    }

    /// The worktree keeps its files, index and HEAD whichever branch it's on.
    fn check_out(&self, worktree: &Path, trust: Trust, checkout: &Checkout) -> Result<()> {
        trust.allow_write()?;
        let allows = match checkout {
            Checkout::New(_) => Changes::can_start_branch,
            _ => Changes::can_switch,
        };
        self.refuse_unless(worktree, allows, "a merge or a conflict is left to finish")?;
        let mut repositories = self.repositories.lock().expect("not poisoned");
        let repository = sample_mut(&mut repositories, worktree)?;
        let here = repository
            .worktrees
            .iter()
            .position(|it| it.path == worktree);
        let here = here.expect("the sample has the worktree");
        let branch = repository.branch_for(checkout, worktree, true)?;
        repository.worktrees[here].head = Head::Branch(branch);
        let upstream = repository.upstream_of(checkout);
        drop(repositories);
        if !matches!(checkout, Checkout::Existing(_)) {
            self.in_worktree(worktree, |state| {
                state.upstream = upstream;
                Ok(())
            })?;
        }
        Ok(())
    }

    /// The samples share one history, so a merge has nothing to bring in, except
    /// [`super::WORK_SETUP`]'s, which stops on conflicts.
    fn merge(&self, worktree: &Path, trust: Trust, branch: &str) -> Result<Merged> {
        trust.allow_write()?;
        self.refuse_unless(
            worktree,
            Changes::can_merge,
            "a merge or a conflict is left to finish",
        )?;
        let repository = self.sample(worktree)?;
        let mut local = repository.branches.iter();
        let mut remote = repository.remote_branches.iter();
        if !local.any(|it| it.name == branch) && !remote.any(|it| it.full_name() == branch) {
            bail!("merge: {branch} - not something we can merge");
        }
        self.in_worktree(worktree, |state| state.merge(branch))
    }

    fn abort_merge(&self, worktree: &Path, trust: Trust) -> Result<()> {
        trust.allow_write()?;
        let refused = "there is no merge to abort (MERGE_HEAD missing)";
        self.refuse_unless(worktree, Changes::can_abort_merge, refused)?;
        self.in_worktree(worktree, |state| {
            state.abort_merge();
            Ok(())
        })
    }

    /// The new worktree has no files and no commits.
    fn add_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        checkout: &Checkout,
    ) -> Result<PathBuf> {
        trust.allow_write()?;
        let mut repositories = self.repositories.lock().expect("not poisoned");
        let repository = sample_mut(&mut repositories, worktree)?;
        if self.has_files(repository, folder) {
            bail!("{} already exists and has files in it", folder.display());
        }
        let branch = repository.branch_for(checkout, worktree, false)?;
        self.note_started(repository, checkout, worktree);
        let last_change = repository.branch_commit(&branch);
        repository.worktrees.push(Worktree {
            path: folder.to_path_buf(),
            head: Head::Branch(branch),
            last_change,
            uncommitted: 0,
            commits_only_here: 0,
        });
        let upstream = repository.upstream_of(checkout);
        drop(repositories);
        self.add_empty(folder);
        self.in_worktree(folder, |state| {
            state.upstream = upstream;
            Ok(())
        })?;
        Ok(folder.to_path_buf())
    }

    fn remove_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        loss: Loss,
    ) -> Result<()> {
        trust.allow_write()?;
        self.remove_sample_worktree(worktree, folder, loss)
    }

    fn delete_branch(
        &self,
        worktree: &Path,
        trust: Trust,
        branch: &str,
        base: Option<&str>,
        loss: Loss,
    ) -> Result<()> {
        trust.allow_write()?;
        self.delete_sample_branch(worktree, branch, base, loss)
    }

    fn unmerged(&self, path: &Path, trust: Trust, base: Option<&str>) -> Result<Unmerged> {
        self.note_trust("unmerged", path, trust)?;
        Ok(self.unmerged_in(&self.sample(path)?, base))
    }

    fn end_settling(&self, worktree: &Path, trust: Trust, popped: Option<&Popped>) -> Result<()> {
        trust.allow_write()?;
        let allows = |changes: &Changes| changes.conflicted_count() == 0;
        self.refuse_unless(worktree, allows, "a conflict is left to settle")?;
        self.in_worktree(worktree, |state| {
            let merged = match &state.in_progress {
                Some(InProgress::Settling(settling)) => settling.merged.as_ref(),
                _ => None,
            };
            if popped.is_some_and(|popped| merged != Some(&popped.merged)) {
                bail!("the stash's conflicts were ended by something else");
            }
            state.end_settling();
            Ok(())
        })?;
        if let Some(popped) = popped {
            let root = self.sample(worktree)?.root;
            let mut stashes = self.stashes.lock().expect("not poisoned");
            let stashes = stashes.entry(root).or_default();
            stashes.retain(|made| made.stash.sha != popped.sha);
        }
        Ok(())
    }

    fn stash(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()> {
        trust.allow_write()?;
        self.refuse_write(RefusedWrite::Stash, worktree)?;
        self.refuse_unless(
            worktree,
            Changes::can_stash,
            "there are no changes to stash, or a conflict is left to resolve",
        )?;
        let files = self.in_worktree(worktree, |state| Ok(state.set_aside()))?;
        self.keep_stash(worktree, message, files).map(drop)
    }

    /// Refuses when a file it brings back is uncommitted, unless it's a new one and another
    /// conflicts.
    fn restore_stash(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        restore: Restore,
    ) -> Result<Restored> {
        trust.allow_write()?;
        self.refuse_unless(
            worktree,
            Changes::can_apply_stash,
            "a conflict is left to resolve",
        )?;
        let root = self.sample(worktree)?.root;
        let mut stashes = self.stashes.lock().expect("not poisoned");
        let stashes = stashes.entry(root).or_default();
        let Some(index) = stashes.iter().position(|made| made.stash.sha == sha) else {
            bail!("there's no stash {sha}");
        };
        let restored =
            self.in_worktree(worktree, |state| state.bring_back(&stashes[index].files))?;
        if restore == Restore::Pop && restored == Restored::Clean {
            stashes.remove(index);
        }
        Ok(restored)
    }

    fn drop_stash(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()> {
        trust.allow_write()?;
        let root = self.sample(worktree)?.root;
        let mut stashes = self.stashes.lock().expect("not poisoned");
        let stashes = stashes.entry(root).or_default();
        let before = stashes.len();
        stashes.retain(|made| made.stash.sha != sha);
        if stashes.len() == before {
            bail!("there's no stash {sha}");
        }
        Ok(())
    }

    fn discard(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        message: &str,
    ) -> Result<String> {
        trust.allow_write()?;
        self.refuse_write(RefusedWrite::Stash, worktree)?;
        self.refuse_unless(
            worktree,
            Changes::can_stash,
            "there are no changes to stash, or a conflict is left to resolve",
        )?;
        let files = self.in_worktree(worktree, |state| {
            if state.deletion_is_staged(paths) {
                bail!("a staged deletion did not match any files");
            }
            Ok(state.set_aside_at(paths))
        })?;
        if files.is_empty() {
            bail!("there are no changes to stash");
        }
        let sha = self.keep_stash(worktree, message, files)?;
        Ok(sha.to_string())
    }

    /// A clone of a sample, named by one of its worktrees' paths, is on that worktree's branch.
    /// Any other clone is on main, as of now. Either has its branch on origin too, which it tracks.
    /// Neither has files or changes.
    fn clone_repository(&self, url: &str, path: &Path) -> Result<()> {
        let worktree = self.sample(Path::new(url)).ok().and_then(|sample| {
            let mut worktrees = sample.worktrees.into_iter();
            worktrees.find(|worktree| worktree.path == Path::new(url))
        });
        let (branch, when) = worktree
            .and_then(|worktree| Some((worktree.head.branch()?.clone(), worktree.last_change)))
            .unwrap_or_else(|| ("main".into(), clock::now()));
        let branch_at = |name: String| Branch {
            name: name.into(),
            last_commit: when,
            upstream: Some(Tracking::Counts {
                ahead: 0,
                behind: 0,
            }),
        };
        let branches = vec![branch_at(branch.to_string())];
        let remote = vec![RemoteBranch::new("origin", &branch, when)];
        self.make(path, branch, when, branches, remote)?;
        self.in_worktree(path, |state| {
            state.upstream = Some(Upstream {
                remote: "origin".into(),
                behind: 0,
            });
            Ok(())
        })
    }

    /// As Git makes one: on main, with no commits, so no branches yet.
    fn init(&self, path: &Path) -> Result<()> {
        let when = SystemTime::UNIX_EPOCH;
        self.make(path, "main".into(), when, Vec::new(), Vec::new())
    }
}

fn sample_mut<'a>(
    repositories: &'a mut [Repository],
    worktree: &Path,
) -> Result<&'a mut Repository> {
    repositories
        .iter_mut()
        .find(|repository| repository.worktrees.iter().any(|it| it.path == worktree))
        .ok_or_else(|| FixtureGap(format!("{} has no sample", worktree.display())).into())
}

impl Repository {
    /// The branch `checkout` checks out, run in the worktree at `here`, created if it's new, and
    /// refused as Git refuses it. A branch checked out `here` is only free when `replacing` it.
    fn branch_for(
        &mut self,
        checkout: &Checkout,
        here: &Path,
        replacing: bool,
    ) -> Result<SharedString> {
        let name = checkout.branch();
        let known = |branches: &[Branch], name: &str| branches.iter().any(|it| it.name == name);
        if let Checkout::Existing(_) = checkout {
            if !known(&self.branches, name) {
                bail!("there's no branch named {name}");
            }
            if let Some(other) = self.checked_out(name)
                && (!replacing || other != here)
            {
                bail!("{name} is checked out at {}", other.display());
            }
            return Ok(name.clone());
        }
        if name.is_empty() || name.contains(char::is_whitespace) {
            bail!("{name:?} isn't a valid branch name");
        }
        if known(&self.branches, name) {
            bail!("a branch named {name} already exists");
        }
        let last_commit = match checkout {
            Checkout::NewFrom { start, .. }
            | Checkout::Track {
                upstream: start, ..
            } => {
                let mut remote = self.remote_branches.iter();
                if !known(&self.branches, start) && !remote.any(|it| it.full_name() == start) {
                    bail!("there's no branch named {start}");
                }
                self.branch_commit(start)
            }
            _ => {
                let here = self.worktrees.iter().find(|it| it.path == here);
                here.map_or(SystemTime::UNIX_EPOCH, |here| here.last_change)
            }
        };
        let upstream = matches!(checkout, Checkout::Track { .. }).then_some(Tracking::Counts {
            ahead: 0,
            behind: 0,
        });
        self.branches.push(Branch {
            name: name.clone(),
            last_commit,
            upstream,
        });
        Ok(name.clone())
    }

    /// What the branch `checkout` creates tracks, level with it. `None` for an existing branch,
    /// whose upstream the sample doesn't keep.
    fn upstream_of(&self, checkout: &Checkout) -> Option<Upstream> {
        let Checkout::Track { upstream, .. } = checkout else {
            return None;
        };
        let mut remote = self.remote_branches.iter();
        let remote = remote.find(|it| it.full_name() == upstream)?;
        Some(Upstream {
            remote: remote.remote().to_owned().into(),
            behind: 0,
        })
    }

    /// When the local or remote branch `name` was last committed to, or the epoch for none.
    fn branch_commit(&self, name: &str) -> SystemTime {
        let local = self.branches.iter().map(|it| (&it.name, it.last_commit));
        let remote = self.remote_branches.iter();
        let remote = remote.map(|it| (it.full_name(), it.last_commit));
        let mut branches = local.chain(remote);
        let branch = branches.find(|(branch, _)| *branch == name);
        branch.map_or(SystemTime::UNIX_EPOCH, |(_, last_commit)| last_commit)
    }
}

#[cfg(test)]
mod tests;
