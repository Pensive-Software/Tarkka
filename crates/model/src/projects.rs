//! The projects Tarkka knows about, with their worktrees and branches.

mod amend;
mod blame;
mod changes;
mod commit;
mod conflicts;
mod create;
mod discard;
mod documents;
mod ended;
mod git_check;
mod language_servers;
mod linked;
mod operations;
mod popped;
mod pull_request;
mod recent;
mod removal;
mod revert;
mod saves;
mod shared;
mod tabs;
mod trust;
mod unsent_comments;
mod writes;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

pub use amend::Amended;
use anyhow::Result;
use changes::ChangesRead;
pub use commit::CommitRead;
pub use conflicts::{ConflictDocuments, ConflictedFile};
pub use discard::Discarded;
pub use documents::{Opened, Opening};
use futures::future::Shared;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task};
pub use language_servers::{ServerChoices, ServerItems, ServerWork};
pub use operations::{Finished, GitWork, Operation};
pub use saves::UnsavedWorktree;
pub use settings::ProjectId;
pub use shared::PROJECT_THEMES;
pub use trust::{Trust, TrustedRepositories};
pub use unsent_comments::{CommentedCode, CommentsOn, UnsentComment, UnsentPage, UnsentSummary};
pub use writes::skipped_conflicted;

use crate::{
    Backend, Changes, Claims, Failure, FileChange, FileKey, GitBackend, Load, OpenedFolders,
    Origin, PackageFile, Popped, RecentProject, Repository, RunConfig, Source, TomlFile, Unmerged,
    Version, WorktreeFiles, clock,
    generation::{Generation, Ticket},
    queue::Queue,
};

/// A repository Tarkka has opened.
#[derive(Clone, Debug)]
pub struct Project {
    pub id: ProjectId,
    pub name: SharedString,
    /// When Tarkka last opened it.
    pub last_opened: SystemTime,
    pub repository: Repository,
}

impl Project {
    /// The name's first letter in upper case, for the letter tile that stands in for an icon.
    pub fn initial(&self) -> SharedString {
        self.name
            .chars()
            .next()
            .map(|letter| letter.to_uppercase().to_string().into())
            .unwrap_or_default()
    }
}

/// What a worktree has checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(SharedString),
    /// No branch until the rebase of this one ends, which moves it.
    Rebasing(SharedString),
    /// No branch, only the commit with this SHA.
    Detached(SharedString),
}

impl Head {
    /// The branch checked out.
    pub fn branch(&self) -> Option<&SharedString> {
        match self {
            Self::Branch(branch) => Some(branch),
            Self::Rebasing(_) | Self::Detached(_) => None,
        }
    }

    /// The branch Git lets no other worktree check out: the one checked out, or being rebased.
    pub fn held(&self) -> Option<&SharedString> {
        match self {
            Self::Branch(branch) | Self::Rebasing(branch) => Some(branch),
            Self::Detached(_) => None,
        }
    }

    /// What the worktree goes by in a list.
    pub fn name(&self) -> SharedString {
        self.held().cloned().unwrap_or_else(|| "detached".into())
    }
}

/// A checkout of a repository.
#[derive(Clone, Debug)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: Head,
    /// The later of the branch's newest commit and the newest uncommitted change.
    pub last_change: SystemTime,
    /// How many files have uncommitted changes, untracked ones too.
    pub uncommitted: usize,
    /// How many commits its detached head has that no branch, remote branch or tag has, so that
    /// only this worktree keeps them. None on a branch.
    pub commits_only_here: usize,
}

#[derive(Clone, Debug)]
pub struct Branch {
    pub name: SharedString,
    pub last_commit: SystemTime,
    /// How it compares with the remote branch it tracks, or `None` when it tracks none.
    pub upstream: Option<Tracking>,
}

/// A local branch against the remote branch it tracks, as of the last fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking {
    /// Commits only the local branch has, and commits only the remote one has.
    Counts { ahead: usize, behind: usize },
    /// The remote branch was deleted, usually because its pull request merged.
    Gone,
}

/// A branch fetched from a remote. The remote's name and the branch's can both have a `/` in
/// them, so the two are kept apart and joined only here, into the name Git takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteBranch {
    /// `remote/name`
    full_name: SharedString,
    /// Where the remote's name ends in `full_name`.
    remote_len: usize,
    pub last_commit: SystemTime,
}

impl RemoteBranch {
    pub fn new(remote: &str, name: &str, last_commit: SystemTime) -> Self {
        Self {
            full_name: format!("{remote}/{name}").into(),
            remote_len: remote.len(),
            last_commit,
        }
    }

    pub fn remote(&self) -> &str {
        &self.full_name[..self.remote_len]
    }

    /// Its name on the remote, which a local branch copying it takes.
    pub fn name(&self) -> &str {
        &self.full_name[self.remote_len + 1..]
    }

    /// The name Git knows it by, such as `origin/release/1.9`.
    pub fn full_name(&self) -> &SharedString {
        &self.full_name
    }
}

/// A branch or worktree to show as one piece of work. A branch that is checked out shows once,
/// as its worktree.
#[derive(Clone, Debug)]
pub struct Work {
    pub project: ProjectId,
    pub name: SharedString,
    pub kind: WorkKind,
    pub last_change: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkKind {
    /// Checked out in the project's root.
    Main,
    /// Checked out in a linked worktree at this path.
    Linked(PathBuf),
    /// Not checked out anywhere.
    Branch,
}

pub enum ProjectsEvent {
    /// The themes the project shares were read, and changed.
    ThemesRead(ProjectId),
    /// The user trusted a repository or stopped trusting one, so the list is saved.
    TrustChanged,
}

impl EventEmitter<ProjectsEvent> for Projects {}

/// How long a discard or an amend can be undone once nothing holds it.
pub const UNDO_FOR: Duration = Duration::from_secs(8);

/// What Tarkka has read and the user has chosen for one project.
#[derive(Default)]
struct ProjectState {
    run_configs: Vec<RunConfig>,
    /// The project file as last read, so reading it again reports a mistake in it only once.
    project_file: Option<Version>,
    package_file: PackageFile,
    /// Picked by the user, over the one the project file names.
    chosen_base: Option<SharedString>,
    /// Whether its earlier commits leave out merges, listing only the commits they brought in.
    hides_merges: bool,
    /// None until read.
    themes: Option<Vec<TomlFile>>,
    /// When a background fetch last started.
    fetched: Option<SystemTime>,
    /// When a fetch last finished, the user's or a background one.
    fetch_finished: Option<SystemTime>,
    /// The last background fetch, which says whether a remote branch moved, at once once done.
    fetching: Option<Shared<Task<bool>>>,
    /// The commits the base lacks of each branch. None until read.
    unmerged: Option<Arc<Unmerged>>,
}

/// Tags the reads of a worktree's files.
enum FilesRead {}

/// What Tarkka has read and opened in one worktree. The views showing the worktree observe it, so
/// a change in one worktree redraws only them.
#[derive(Default)]
pub struct WorktreeState {
    /// None until a read starts.
    changes: Option<Load<Arc<Changes>>>,
    reads: Generation<ChangesRead>,
    /// How many writes to Git's index the changes show that Git hasn't made yet.
    unwritten: usize,
    /// How many of the base's commits the changes are read with.
    earlier: usize,
    files: Option<Arc<WorktreeFiles>>,
    file_reads: Generation<FilesRead>,
    /// One that can't be read has nothing in it, and is still read again with the files, since a
    /// build can delete a folder and make it again.
    opened_folders: Arc<OpenedFolders>,
    /// What each pull request read here changes.
    compared: HashMap<Source, Vec<FileChange>>,
    /// Each commit opened here, by its SHA in full.
    commits: HashMap<SharedString, commit::Entry>,
    /// Files open as documents, or being read as one.
    documents: HashMap<FileKey, documents::Entry>,
    /// Discards that can still be undone, oldest first.
    discarded: Vec<discard::Pending>,
    /// The amend that can still be undone.
    amended: Option<amend::Pending>,
    popped: Option<Popped>,
    /// The last revert, while it can be taken back.
    reverted: Option<revert::Kept>,
}

/// Every known project, cached so that reading it never runs Git.
pub struct Projects {
    pub projects: Vec<Project>,
    /// The time ages are measured from, fixed in fixtures so mocks don't change. The clock
    /// otherwise.
    pub as_of: Option<SystemTime>,
    /// By path, once something about the worktree is asked for.
    worktrees: HashMap<PathBuf, Entity<WorktreeState>>,
    /// Once something about the project is read or chosen.
    project_states: HashMap<ProjectId, ProjectState>,
    /// The languages [`Self::set_languages`] was given.
    configured_languages: Arc<language::Registry>,
    /// Those with each language server installed, which documents resolve with.
    languages: Arc<language::Registry>,
    language_servers: Option<language_servers::LanguageServers>,
    /// The servers and options settings chose for each project, once they have.
    server_choices: HashMap<ProjectId, ServerChoices>,
    /// The repositories code may run from, once known.
    trusted: Option<TrustedRepositories>,
    git: Backend<dyn GitBackend>,
    /// Git commands that change the repository, such as staging, committing and pushing, one at
    /// a time, so each sees the one before it and two never both need the index's lock.
    writes: Queue,
    /// Work started for a view, which runs to the end even if the view goes.
    running: HashSet<Operation>,
    /// Held by the window title bars that show how clones and new repositories went.
    made_claims: Claims<operations::Made>,
    /// Held by the controls on screen that show how Git work in a worktree went.
    git_claims: Claims<(PathBuf, GitWork)>,
    /// Held by the controls on screen that show work while it runs.
    shown: Claims<Operation>,
    /// Held by the views of the worktrees that are open.
    open: Claims<PathBuf>,
    /// The projects remembered for the next launch, once [`Self::launch`] gives a backend.
    recent: Option<recent::Recent>,
    tabs: tabs::RememberedTabs,
    git_check: git_check::GitCheck,
    unsent: Vec<UnsentPage>,
}

impl WorktreeState {
    /// The files in the worktree, once read. Shared, as the changes are.
    pub fn files(&self) -> Option<&Arc<WorktreeFiles>> {
        self.files.as_ref()
    }

    pub fn opened_folders(&self) -> &Arc<OpenedFolders> {
        &self.opened_folders
    }

    /// What `source` changes, as last read.
    pub fn changed_files(&self, source: &Source) -> &[FileChange] {
        let files = match source {
            Source::Uncommitted => self.changes().map(|changes| &*changes.uncommitted),
            Source::Commit(sha) => self.commit_files(sha).map(|files| &**files),
            Source::Between { .. } => self.compared.get(source).map(Vec::as_slice),
            Source::Supplied { .. } => None,
        };
        files.unwrap_or_default()
    }

    /// Whether the changes show something Git hasn't written yet, so what's on disk may be from
    /// before it.
    pub fn is_writing(&self) -> bool {
        self.unwritten > 0
    }
}

impl Projects {
    /// No projects yet, reading Git through `git`.
    pub fn new(git: Arc<dyn GitBackend>) -> Self {
        Self {
            projects: Vec::new(),
            as_of: None,
            worktrees: HashMap::new(),
            project_states: HashMap::new(),
            configured_languages: Arc::new(language::Registry::default()),
            languages: Arc::new(language::Registry::default()),
            language_servers: None,
            server_choices: HashMap::new(),
            trusted: None,
            git: Backend::new(git, Origin::Git),
            writes: Queue::default(),
            running: HashSet::new(),
            made_claims: Claims::default(),
            git_claims: Claims::default(),
            shown: Claims::default(),
            open: Claims::default(),
            recent: None,
            tabs: tabs::RememberedTabs::default(),
            git_check: git_check::GitCheck::default(),
            unsent: Vec::new(),
        }
    }

    /// Adds the repository that contains `path`, resolving to its project and the worktree that
    /// `path` is in. Opening one that's already here reads it again.
    pub fn open(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<(ProjectId, PathBuf)>> {
        let title = format!("Couldn't open {}", path.display());
        let read = self.call_git(
            &path,
            title,
            |git, path, trust| {
                let repository = git.repository(path, trust)?;
                let worktree = git.worktree_at(&repository, path);
                Ok((repository, worktree))
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let (repository, worktree) = read.await?;
            this.update(cx, |this, cx| {
                let (root, opened) = (repository.root.clone(), clock::now());
                let id = this.change_trust(|this| this.add(repository, opened), cx);
                this.remember(
                    RecentProject {
                        root,
                        worktree: worktree.clone(),
                        opened,
                    },
                    cx,
                );
                cx.notify();
                (id, worktree)
            })
        })
    }

    /// Adds `repository` as opened at `opened`, or updates the project already at its root.
    pub(crate) fn add(&mut self, repository: Repository, opened: SystemTime) -> ProjectId {
        let root = &repository.root;
        if let Some(known) = self
            .projects
            .iter_mut()
            .find(|known| &known.repository.root == root)
        {
            known.repository = repository;
            known.last_opened = opened;
            return known.id;
        }
        let id = ProjectId(
            self.projects
                .iter()
                .map(|project| project.id.0 + 1)
                .max()
                .unwrap_or(0),
        );
        let name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.projects.push(Project {
            id,
            name: name.into(),
            last_opened: opened,
            repository,
        });
        id
    }

    /// Reads again what Git may have changed outside Tarkka, as a commit or checkout in a
    /// terminal does: the project's worktrees, branches, themes and what it offers to run, and the
    /// changes and files of the worktree at `worktree`, with its open uncommitted files. Each
    /// failure is reported. The worktree's language servers hear that any file may have changed.
    pub fn refresh(&mut self, project: ProjectId, worktree: PathBuf, cx: &mut Context<Self>) {
        self.language_server_files_changed(&worktree);
        self.read_repository(project, cx).detach();
        self.read_themes(project, cx).detach();
        self.read_runnable(project, cx);
        self.read_changes(worktree.clone(), cx).detach();
        self.read_files(worktree, cx).detach();
    }

    /// Reads the project's worktrees and branches again, and what the base lacks of each branch.
    /// Each failure is reported.
    pub fn read_worktrees(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        // Reading the repository counts them again once they've been counted.
        if self.unmerged(project).is_none() {
            self.read_unmerged(project, cx).detach();
        }
        self.read_repository(project, cx).detach();
    }

    /// Reads the project's worktrees, branches and identity again, so a repository put where it
    /// was stops being trusted. Unlike [`Self::open`], this leaves when it was last opened alone.
    pub fn read_repository(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Ok(()));
        };
        let title = format!("Couldn't read {}", root.display());
        let read = self.call_git(
            &root,
            title,
            |git, root, trust| git.repository(root, trust),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let repository = read.await?;
            this.update(cx, |this, cx| {
                this.change_trust(
                    |this| {
                        if let Some(known) = this.projects.iter_mut().find(|it| it.id == project) {
                            known.repository = repository;
                        }
                    },
                    cx,
                );
                this.reread_unmerged(project, cx);
                cx.notify();
            })
        })
    }

    /// Lists the files in the worktree at `worktree`, replacing what's cached, and reads the
    /// ignored folders opened so far again. As with the changes, a read that finishes after a newer
    /// one started is dropped.
    pub fn read_files(&mut self, worktree: PathBuf, cx: &mut Context<Self>) -> Task<Result<()>> {
        let (ticket, opened) = self.update_worktree(&worktree, cx, |state, _| {
            (state.file_reads.advance(), state.opened_folders.clone())
        });
        let read = self.call_git(
            &worktree,
            "Couldn't list files",
            move |git, path, trust| {
                let files = git.files(path, trust)?;
                let read = |folder: &PathBuf| {
                    let contents = git.read_folder(path, folder).unwrap_or_default();
                    (folder.clone(), Arc::new(contents))
                };
                Ok((files, opened.keys().map(read).collect()))
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let (files, folders) = read.await?;
            this.update(cx, |this, cx| {
                this.finish_listing(&worktree, ticket, files, folders, cx)
            })
        })
    }

    /// Reads what's in the ignored folder at `folder`, which counts as opened from now on.
    pub fn open_ignored_folder(
        &mut self,
        worktree: PathBuf,
        folder: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.update_worktree(&worktree, cx, |state, _| {
            let opened = Arc::make_mut(&mut state.opened_folders);
            opened.entry(folder.clone()).or_default();
        });
        let title = format!("Couldn't open {}", folder.display());
        let read = self.git.call(
            title,
            {
                let (worktree, folder) = (worktree.clone(), folder.clone());
                move |git| git.read_folder(&worktree, &folder)
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let contents = Arc::new(read.await.unwrap_or_default());
            this.update(cx, |this, cx| {
                this.update_worktree(&worktree, cx, |state, cx| {
                    Arc::make_mut(&mut state.opened_folders).insert(folder, contents);
                    cx.notify();
                })
            })
            .ok();
        })
        .detach();
    }

    fn finish_listing(
        &mut self,
        worktree: &Path,
        ticket: Ticket<FilesRead>,
        files: WorktreeFiles,
        folders: OpenedFolders,
        cx: &mut App,
    ) {
        let state = self.read_worktree(worktree, cx);
        if state.is_some_and(|state| state.file_reads.current() == ticket) {
            self.update_worktree(worktree, cx, |state, _| {
                Arc::make_mut(&mut state.opened_folders).extend(folders)
            });
            self.insert_files(worktree, files, cx);
        }
    }

    /// Creates an empty file at `path` in `worktree`, then lists the files and reads the changes
    /// again, so it shows as untracked. Fails, leaving the file alone, when something is already
    /// there, which toasts unless `claims` is claimed then. A read that fails after the file is
    /// created reports itself, and doesn't make the creation fail.
    pub fn create_file(
        &mut self,
        worktree: PathBuf,
        path: PathBuf,
        claims: &Claims,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let created = self.git.call(
            Failure::unless_claimed("Couldn't create file", claims, ()),
            {
                let worktree = worktree.clone();
                move |git| git.create_file(&worktree, &path)
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            created.await?;
            let (files, changes) = this.update(cx, |this, cx| {
                let files = this.read_files(worktree.clone(), cx);
                (files, this.read_changes(worktree, cx))
            })?;
            files.await.ok();
            changes.await.ok();
            Ok(())
        })
    }

    pub(crate) fn insert_files(&mut self, worktree: &Path, files: WorktreeFiles, cx: &mut App) {
        self.update_worktree(worktree, cx, |state, cx| {
            state.files = Some(Arc::new(files));
            cx.notify();
        });
    }

    fn project_state(&self, project: ProjectId) -> Option<&ProjectState> {
        self.project_states.get(&project)
    }

    fn project_state_mut(&mut self, project: ProjectId) -> &mut ProjectState {
        self.project_states.entry(project).or_default()
    }

    /// What's read and opened in the worktree at `worktree`, for a view to show and observe.
    pub fn worktree(&mut self, worktree: &Path, cx: &mut App) -> Entity<WorktreeState> {
        let state = self.worktrees.entry(worktree.to_path_buf());
        state
            .or_insert_with(|| cx.new(|_| WorktreeState::default()))
            .clone()
    }

    /// What's read and opened in the worktree at `worktree`, once anything is.
    pub fn read_worktree<'a>(&self, worktree: &Path, cx: &'a App) -> Option<&'a WorktreeState> {
        Some(self.worktrees.get(worktree)?.read(cx))
    }

    /// Changes what's read and opened in the worktree at `worktree`. Only `update` notifies its
    /// views, and only when they'd show something new.
    fn update_worktree<R>(
        &mut self,
        worktree: &Path,
        cx: &mut App,
        update: impl FnOnce(&mut WorktreeState, &mut Context<WorktreeState>) -> R,
    ) -> R {
        self.worktree(worktree, cx).update(cx, update)
    }

    /// Keeps `project_id` in the Git config of `id`'s repository, so its settings file finds it
    /// wherever it's moved.
    pub fn set_project_id(&mut self, id: ProjectId, project_id: String, cx: &mut Context<Self>) {
        let Some(project) = self.projects.iter_mut().find(|project| project.id == id) else {
            return;
        };
        project.repository.identity.id = Some(project_id.clone());
        let root = project.repository.root.clone();
        self.call_git(
            &root,
            "Couldn't keep the project's id in its Git config",
            move |git, root, trust| git.set_project_id(root, trust, &project_id),
            cx,
        )
        .detach();
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// Most recently opened first.
    pub fn recent(&self) -> Vec<&Project> {
        let mut projects: Vec<_> = self.projects.iter().collect();
        projects.sort_by_key(|project| std::cmp::Reverse(project.last_opened));
        projects
    }

    /// The branch checked out in the worktree that opening the project shows.
    pub fn current_branch(&self, id: ProjectId) -> Option<&SharedString> {
        self.branch(id, self.last_shown(id)?)
    }

    /// The branch checked out in the project's worktree at `worktree`, or none when its head is
    /// detached.
    pub fn branch(&self, id: ProjectId, worktree: &Path) -> Option<&SharedString> {
        self.head(id, worktree)?.branch()
    }

    pub fn head(&self, id: ProjectId, worktree: &Path) -> Option<&Head> {
        let mut worktrees = self.project(id)?.repository.worktrees.iter();
        Some(&worktrees.find(|it| it.path == worktree)?.head)
    }

    /// Every worktree and branch, newest change first.
    pub fn work(&self) -> Vec<Work> {
        let mut work = Vec::new();
        for project in &self.projects {
            let Repository {
                root,
                worktrees,
                branches,
                ..
            } = &project.repository;
            work.extend(worktrees.iter().map(|worktree| Work {
                project: project.id,
                name: worktree.head.name(),
                kind: if &worktree.path == root {
                    WorkKind::Main
                } else {
                    WorkKind::Linked(worktree.path.clone())
                },
                last_change: worktree.last_change,
            }));
            work.extend(
                branches
                    .iter()
                    .filter(|branch| project.repository.checked_out(&branch.name).is_none())
                    .map(|branch| Work {
                        project: project.id,
                        name: branch.name.clone(),
                        kind: WorkKind::Branch,
                        last_change: branch.last_commit,
                    }),
            );
        }
        work.sort_by_key(|work| std::cmp::Reverse(work.last_change));
        work
    }

    pub fn now(&self) -> SystemTime {
        self.as_of.unwrap_or_else(clock::now)
    }

    /// Work that changed within `window` of now, newest first.
    pub fn active(&self, window: Duration) -> Vec<Work> {
        let now = self.now();
        self.work()
            .into_iter()
            .filter(|work| {
                now.duration_since(work.last_change)
                    .is_ok_and(|age| age <= window)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
