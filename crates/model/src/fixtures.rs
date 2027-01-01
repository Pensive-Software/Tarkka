//! Sample projects and changes for mocks and tests: tarkka's are the ones drawn on the design
//! canvases.

mod changes;
pub mod contract;
mod fake_config;
mod fake_forge;
mod fake_git;
mod fake_language_server;
mod fake_pty;
mod fake_recent;
mod fake_updates;
mod incoming;
mod on_branch;
mod project_worktree;
pub mod pull_requests;
pub mod reading;
pub mod states;

pub use changes::changes;
pub use fake_config::FakeConfig;
pub use fake_forge::FakeForge;
pub use fake_git::{
    FailingRead, FakeGit, RefusedWrite, RemoteCall, SAMPLE_PROJECT_THEME, Tree, line_counts,
};
pub use fake_language_server::{FAKE_JAVA_SERVERS, FAKE_SERVER, FakeLanguageServers};
pub use fake_pty::FakePty;
pub use fake_recent::FakeRecent;
pub use fake_updates::FakeUpdates;
pub use incoming::{Incoming, WORK_SETUP, icon, in_folders, work_setup};
pub use on_branch::{BranchCommit, work_setup_commits};
pub use project_worktree::{ProjectCommit, ProjectWorktree};

pub use crate::pull_request_list::samples::just_read;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::App;

use crate::{
    Branch, Changes, Copying, Earlier, FileChange, GitBackend, Head, Identity, InProgress, LeftBy,
    Load, Merging, PACKAGE_FILE, PackageFile, Picked, ProjectId, Projects, Rebasing, RemoteBranch,
    Replayed, Repository, RunConfig, Staging, Stash, Tracking, Trust, TrustedRepositories,
    Worktree, WorktreeFiles, list_order,
};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

pub const TARKKA: ProjectId = ProjectId(0);
/// The tarkka project's main worktree.
pub const TARKKA_ROOT: &str = "~/Projects/tarkka";
/// A tarkka worktree whose head is detached, as `git bisect` leaves it.
pub const TARKKA_DETACHED: &str = "~/Projects/tarkka-wt/bisect-scroll";
/// A portable syntax sample for editor mocks and tests, outside the sidebar timeline.
pub const SYNTAX_SAMPLE: &str = "review/Greeting.java";
/// A Rust sample that [`FakeLanguageServers`] reports problems, hints and hovers in, also outside
/// the timeline.
pub const LANGUAGE_SAMPLE: &str = "review/greeting.rs";
pub const HARBOR: ProjectId = ProjectId(1);
/// Where the sample harbor repository is. It's partway through a merge, with a conflicted file.
pub const HARBOR_ROOT: &str = "~/code/harbor";
/// The file in [`HARBOR_ROOT`] that two conflicts are left in.
pub const CONFLICTED_SAMPLE: &str = "src/gui/scale.rs";
pub const LANTERN: ProjectId = ProjectId(2);
pub const GLYPH_UI: ProjectId = ProjectId(3);
pub const DOTFILES: ProjectId = ProjectId(4);
/// Where the sample dotfiles repository is. Merging [`WORK_SETUP`] into it stops on conflicts.
pub const DOTFILES_ROOT: &str = "~/dotfiles";
pub const ZED: ProjectId = ProjectId(5);

/// Six projects with worktrees and branches of every age the palette groups by, read through
/// `FakeGit`. Each main worktree's sample changes and files are already read.
pub fn projects(cx: &mut App) -> Projects {
    with_samples_read(projects_on(FakeGit::default()), cx)
}

/// The sample projects, with the worktrees agents left behind in harbor, the commits harbor's base
/// lacks of each branch counted, and harbor fetched four minutes ago.
pub fn leftover_projects(cx: &mut App) -> Projects {
    let git = FakeGit::with_leftovers();
    let unmerged = git
        .unmerged("~/code/harbor".as_ref(), Trust::Trusted, None)
        .expect("a sample repository");
    let mut projects = with_samples_read(projects_on(git), cx);
    projects.insert_unmerged(HARBOR, unmerged);
    projects.insert_fetched(HARBOR, as_of() - Duration::from_secs(4 * 60));
    projects
}

/// The samples once `change` has been done in the worktree at `root`, with its changes read again.
fn projects_after(root: &str, change: impl FnOnce(&FakeGit, &Path), cx: &mut App) -> Projects {
    let root = Path::new(root);
    let git = FakeGit::default();
    change(&git, root);
    let changes = all_changes(&git, root);
    let mut projects = with_samples_read(projects_on(git), cx);
    projects.insert_changes(root, Load::Ready(changes), cx);
    projects
}

/// `projects` with each main worktree's sample changes and files read.
fn with_samples_read(projects: Projects, cx: &mut App) -> Projects {
    let mut projects = with_read(projects, &FakeGit::default(), &repositories(), cx);
    let file = crate::ProjectFile::parse(fake_git::SAMPLE_PROJECT_FILE).expect("the sample parses");
    projects.insert_run_configs(TARKKA, file.run);
    projects
}

/// The sample projects with the first as `git` has it from [`FakeGit::with_first`], which offers to
/// run `run`.
pub fn projects_with_first(git: FakeGit, run: Vec<RunConfig>, cx: &mut App) -> Projects {
    let git = Arc::new(git);
    let mut repositories = repositories();
    repositories[0].0 = git.first();
    let mut projects = opened(git.clone(), &repositories);
    projects.as_of = Some(as_of());
    projects.insert_run_configs(TARKKA, run);
    with_read(projects, &git, &repositories, cx)
}

/// `projects` with the changes and files `git` has in the main worktree of each of `repositories`.
fn with_read(
    mut projects: Projects,
    git: &FakeGit,
    repositories: &[(Repository, SystemTime)],
    cx: &mut App,
) -> Projects {
    for (repository, _) in repositories {
        let root = &repository.root;
        projects.want_earlier(root, usize::MAX, cx);
        let files = git.files(root, Trust::Trusted);
        projects.insert_changes(root, Load::Ready(all_changes(git, root)), cx);
        projects.insert_files(root, files.expect("a sample repository"), cx);
    }
    projects
}

/// The samples, with `text` as tarkka's package.json.
pub fn packaged_projects(text: &str, cx: &mut App) -> Projects {
    let (git, root) = (FakeGit::default(), Path::new(TARKKA_ROOT));
    git.write_file(root, Path::new(PACKAGE_FILE), text.as_bytes())
        .expect("a sample repository");
    let package = PackageFile::read_in(&git, root).expect("a sample repository");
    let mut projects = with_samples_read(projects_on(git), cx);
    projects.insert_package_file(TARKKA, package);
    projects
}

/// A web project's package.json, with more scripts than fit in a menu.
pub const MANY_SCRIPTS: &str = r#"{
  "packageManager": "pnpm@9.1.0",
  "scripts": {
    "dev": "vite --host",
    "build": "tsc -b && vite build",
    "test": "vitest run",
    "lint": "eslint . --max-warnings 0",
    "preview": "vite preview",
    "test:watch": "vitest",
    "test:e2e": "playwright test",
    "test:e2e:ui": "playwright test --ui",
    "test:coverage": "vitest run --coverage",
    "lint:fix": "eslint . --fix",
    "format": "prettier --write .",
    "format:check": "prettier --check .",
    "typecheck": "tsc --noEmit",
    "storybook": "storybook dev -p 6006",
    "storybook:build": "storybook build",
    "db:up": "docker compose up -d db",
    "db:migrate": "drizzle-kit migrate",
    "db:seed": "tsx scripts/seed.ts",
    "db:studio": "drizzle-kit studio",
    "codegen": "graphql-codegen",
    "codegen:watch": "graphql-codegen --watch",
    "i18n:extract": "lingui extract",
    "i18n:compile": "lingui compile",
    "analyze": "vite-bundle-visualizer",
    "clean": "rimraf dist coverage",
    "release": "changeset publish",
    "version": "changeset version",
    "prepare": "husky"
  }
}
"#;

/// The changes `git` reads in the sample worktree at `root`, with every earlier commit.
fn all_changes(git: &FakeGit, root: &Path) -> Changes {
    git.changes(root, Trust::Trusted, Earlier::up_to(usize::MAX), None)
        .expect("a sample repository")
}

/// What the commit at `sha` in the tarkka sample changes, in the order it's listed.
pub fn commit_files(sha: &str) -> Vec<FileChange> {
    let commit = FakeGit::default().commit_changes(TARKKA_ROOT.as_ref(), Trust::Trusted, sha);
    let mut files = commit.expect("a sample commit").files.to_vec();
    files.sort_by_cached_key(|file| list_order(&file.path));
    files
}

/// The tarkka sample's files: its changed files that are on disk, and enough around them for a
/// tree.
pub fn worktree_files() -> WorktreeFiles {
    let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect();
    WorktreeFiles {
        files: paths(&[
            ".gitignore",
            ".tarkka/project.toml",
            ".tarkka/themes/team-dusk.toml",
            "AGENTS.md",
            "Cargo.lock",
            "Cargo.toml",
            "README.md",
            "assets/icons/check.svg",
            "assets/icons/search.svg",
            "crates/components/Cargo.toml",
            "crates/components/src/icon.rs",
            "crates/components/src/lib.rs",
            "crates/components/src/palette.rs",
            "crates/components/src/palette/row.rs",
            "crates/components/src/palette/scope.rs",
            "crates/model/src/lib.rs",
            "crates/model/src/projects.rs",
            "crates/theme/src/colors.rs",
            "crates/theme/src/lib.rs",
            "crates/ui/src/lib.rs",
            "crates/ui/src/palette/mod.rs",
            "crates/ui/src/root.rs",
            "docs/architecture.md",
            "docs/design.md",
            "script/check",
        ]),
        ignored_files: Vec::new(),
        ignored_folders: paths(&["target"]),
    }
}

/// The sample projects, with tarkka's [`stashes`] and its uncommitted files as `uncommitted` leaves
/// them, such as none right after a stash.
pub fn stashed_projects(uncommitted: fn(&mut Vec<FileChange>), cx: &mut App) -> Projects {
    let mut projects = projects(cx);
    let root = PathBuf::from(TARKKA_ROOT);
    let mut changes = Changes::clone(projects.changes(&root, cx).expect("the samples are read"));
    changes.stashes = stashes();
    uncommitted(&mut changes.uncommitted);
    projects.insert_changes(&root, Load::Ready(changes), cx);
    projects
}

/// The sample projects, with tarkka's [`stashes`] and the newest one just popped, which stopped on
/// a conflict in palette.rs.
pub fn stash_popped_projects(cx: &mut App) -> Projects {
    let git = FakeGit::with_stash_popped();
    let root = PathBuf::from(TARKKA_ROOT);
    let mut changes = all_changes(&git, &root);
    changes.stashes = stashes();
    let mut projects = with_samples_read(projects_on(git), cx);
    projects.insert_changes(&root, Load::Ready(changes), cx);
    projects
}

/// The sample projects, with tarkka's changes as `change` leaves them.
fn changed_projects(change: fn(&mut Changes), cx: &mut App) -> Projects {
    let mut projects = projects(cx);
    let root = PathBuf::from(TARKKA_ROOT);
    let mut changes = Changes::clone(projects.changes(&root, cx).expect("the samples are read"));
    change(&mut changes);
    projects.insert_changes(&root, Load::Ready(changes), cx);
    projects
}

/// The sample projects, with tarkka on its main branch, which has more commits than are listed.
pub fn long_main_projects(cx: &mut App) -> Projects {
    changed_projects(
        |changes| {
            changes.base = None;
            changes.earlier.clear();
            changes.cut_off = true;
        },
        cx,
    )
}

/// The sample projects, with tarkka's newest commit just amended under another title.
pub fn amended_projects(cx: &mut App) -> Projects {
    let mut projects = changed_projects(
        |changes| {
            let amended = &mut changes.commits[0];
            amended.title = "feat: open the palette with Ctrl K".into();
            amended.sha = "9c41d07".into();
        },
        cx,
    );
    projects.show_amended(Path::new(TARKKA_ROOT), "5e35ea9", cx);
    projects
}

/// The sample projects, with what `discarded` picks of tarkka's uncommitted files just discarded.
pub fn discarded_projects(discarded: fn(&FileChange) -> bool, cx: &mut App) -> Projects {
    let root = Path::new(TARKKA_ROOT);
    let git = FakeGit::default();
    let changes = all_changes(&git, root);
    let files = changes.uncommitted.iter().filter(|file| discarded(file));
    let paths: Vec<_> = files.map(|file| file.path.clone()).collect();
    let stash = git
        .discard(root, Trust::Trusted, &paths, "Discarded")
        .expect("the samples have it changed");
    let mut projects = with_samples_read(projects_on(git), cx);
    projects.show_discarded(root, &paths, &stash, cx);
    projects
}

/// The sample projects, with an image first among tarkka's uncommitted files.
pub fn image_projects(cx: &mut App) -> Projects {
    projects_after(TARKKA_ROOT, FakeGit::change_image, cx)
}

/// The rebase the samples stop partway through: onto harbor's upstream, on the first of the
/// branch's three commits.
pub fn rebasing() -> Rebasing {
    let commit = |sha: &'static str, title: &'static str| Replayed {
        sha: sha.into(),
        title: title.into(),
    };
    Rebasing {
        joins: ["e92d4a8".into(), "5b80d13".into()],
        onto: "origin/morgan/ui-scaling".into(),
        commits: vec![
            commit("a3f19c2", "feat: scale the GUI with the display"),
            commit("c07be15", "feat: remember each display's scale"),
            commit("e92d4a8", "docs: say how the scale is picked"),
        ],
        step: 1,
        message: "feat: scale the GUI with the display".into(),
        conflicted: Vec::new(),
    }
}

/// The sample projects with harbor partway through [`rebasing`] in place of its merge.
pub fn rebasing_projects(cx: &mut App) -> Projects {
    projects_after(
        HARBOR_ROOT,
        |git, root| git.start_rebase(root, rebasing()),
        cx,
    )
}

/// The sample projects with harbor's conflicts left by popping a stash in place of its merge.
pub fn stash_conflicts_projects(cx: &mut App) -> Projects {
    projects_after(
        HARBOR_ROOT,
        |git, root| git.leave_only_conflicts(root, LeftBy::Stash),
        cx,
    )
}

/// The sample projects with [`WORK_SETUP`] merging into the dotfiles' main, stopped on its
/// conflicts.
pub fn merging_projects(cx: &mut App) -> Projects {
    merging_projects_after(|_, _| {}, cx)
}

/// [`merging_projects`] once another program has done `then` in the dotfiles.
pub fn merging_projects_after(then: impl FnOnce(&FakeGit, &Path), cx: &mut App) -> Projects {
    let merge = |git: &FakeGit, root: &Path| {
        git.merge(root, Trust::Trusted, WORK_SETUP)
            .expect("nothing is staged there");
        then(git, root);
    };
    projects_after(DOTFILES_ROOT, merge, cx)
}

/// The same conflicts, left by another program copying a commit there, which then does `then`.
pub fn cherry_picking_projects(then: impl FnOnce(&FakeGit, &Path), cx: &mut App) -> Projects {
    let copied = Copying {
        picked: Picked {
            sha: "9d2f6c1".into(),
            message: "Set up for work".into(),
        },
        more_follow: false,
        was_empty: false,
    };
    let pick = |git: &FakeGit, root: &Path| {
        git.leave_only_conflicts(root, LeftBy::CherryPick(copied));
        then(git, root);
    };
    merging_projects_after(pick, cx)
}

/// The sample projects with two commits being copied to the dotfiles by another program, which both
/// conflict in tmux.conf. It stops at the first, and then does `then`.
pub fn picking_two_projects(then: impl FnOnce(&FakeGit, &Path), cx: &mut App) -> Projects {
    let second = BranchCommit {
        message: "Number tmux windows from 1",
        files: vec![("tmux.conf", "set -g base-index 1\n".to_owned())],
    };
    picking_and_then_projects(second, then, cx)
}

/// [`picking_two_projects`] with `second` for the second commit.
pub fn picking_and_then_projects(
    second: BranchCommit,
    then: impl FnOnce(&FakeGit, &Path),
    cx: &mut App,
) -> Projects {
    let pick = |git: &FakeGit, root: &Path| {
        let (path, trusted) = (Path::new("tmux.conf"), Trust::Trusted);
        git.write_file(root, path, b"set -g mouse on\n")
            .and_then(|()| git.set_staged(root, trusted, &[path.into()], true))
            .and_then(|()| git.commit(root, trusted, "Turn on the mouse in tmux"))
            .expect("nothing is staged there");
        let first = BranchCommit {
            message: "Keep more history in tmux",
            files: vec![("tmux.conf", "set -g history-limit 50000\n".to_owned())],
        };
        let split = ("tmux.conf", "set -g mouse off\n");
        git.cherry_pick(root, split, vec![first, second]);
        then(git, root);
    };
    projects_after(DOTFILES_ROOT, pick, cx)
}

/// The sample projects with a commit of the dotfiles just reverted, which conflicts when a later
/// one `changed_again` what it did.
pub fn reverted_projects(changed_again: bool, cx: &mut App) -> Projects {
    let mut reverted = None;
    let revert = |git: &FakeGit, root: &Path| {
        let path = Path::new("tmux.conf");
        let commit = |text: &str, title: &str| {
            git.write_file(root, path, text.as_bytes())?;
            git.set_staged(root, Trust::Trusted, &[path.into()], true)?;
            git.commit(root, Trust::Trusted, title)?;
            git.changes(root, Trust::Trusted, Earlier::up_to(0), None)
        };
        let made = commit("set -g mouse on\n", "Turn on the mouse in tmux").and_then(|made| {
            if changed_again {
                commit("set -g mouse off\n", "Turn the mouse off again")?;
            }
            let sha = made.head.unwrap_or_default();
            git.revert(root, Trust::Trusted, &sha)
        });
        reverted = Some(made.expect("nothing is staged there"));
    };
    let mut projects = projects_after(DOTFILES_ROOT, revert, cx);
    let reverted = reverted.expect("it was just reverted");
    projects.show_reverted(Path::new(DOTFILES_ROOT), reverted, cx);
    projects
}

/// [`merging_projects_after`] when the merge brings in `more` too.
pub fn merging_more_projects(
    more: Vec<Incoming>,
    then: impl FnOnce(&FakeGit, &Path),
    cx: &mut App,
) -> Projects {
    let merge = |git: &FakeGit, root: &Path| {
        git.bring_in(root, more);
        git.merge(root, Trust::Trusted, WORK_SETUP)
            .expect("nothing is staged there");
        then(git, root);
    };
    projects_after(DOTFILES_ROOT, merge, cx)
}

/// The sample projects with the dotfiles on [`WORK_SETUP`], whose pull rebases it onto main and
/// stops on the first of its commits, once `then` has been done there.
pub fn rebasing_work_setup_projects(then: impl FnOnce(&FakeGit, &Path), cx: &mut App) -> Projects {
    let rebase = |git: &FakeGit, root: &Path| {
        git.diverge(root, work_setup_commits());
        git.pull_with(root, Trust::Trusted, crate::Reconcile::Rebase)
            .expect("nothing is uncommitted there");
        then(git, root);
    };
    projects_after(DOTFILES_ROOT, rebase, cx)
}

/// The sample projects with the dotfiles' main one commit behind [`WORK_SETUP`], so pulling is what
/// stops on the conflicts.
pub fn conflicting_pull_projects(cx: &mut App) -> Projects {
    projects_after(
        DOTFILES_ROOT,
        |git, root| git.fall_behind(root, WORK_SETUP),
        cx,
    )
}

/// The sample projects with tarkka's detached worktree read. It has the main worktree's changes,
/// partway through merging master when `merging` is set.
pub fn detached_projects(merging: bool, cx: &mut App) -> Projects {
    let mut projects = projects(cx);
    let root = PathBuf::from(TARKKA_ROOT);
    let mut changes = Changes::clone(projects.changes(&root, cx).expect("the samples are read"));
    changes.in_progress = merging.then(|| merging_master(Vec::new()));
    projects.insert_changes(Path::new(TARKKA_DETACHED), Load::Ready(changes), cx);
    projects
}

/// The samples with tarkka partway through merging master, which stopped on two files that are
/// settled now.
pub fn merge_settled_projects(cx: &mut App) -> Projects {
    let settled = |changes: &Changes| {
        let staged = changes.uncommitted.iter();
        let staged = staged.filter(|file| file.staging() == Staging::Staged);
        merging_master(staged.map(|file| file.path.clone()).collect())
    };
    in_progress_projects(settled, cx)
}

/// The samples with tarkka partway through what `in_progress` makes of its changes.
pub fn in_progress_projects(
    in_progress: impl FnOnce(&Changes) -> InProgress,
    cx: &mut App,
) -> Projects {
    let mut projects = projects(cx);
    let root = PathBuf::from(TARKKA_ROOT);
    let mut changes = Changes::clone(projects.changes(&root, cx).expect("the samples are read"));
    changes.in_progress = Some(in_progress(&changes));
    projects.insert_changes(&root, Load::Ready(changes), cx);
    projects
}

/// Merging master, which stopped on the files at `conflicted`.
pub fn merging_master(conflicted: Vec<PathBuf>) -> InProgress {
    InProgress::Merge(Merging {
        joins: ["5e35ea9".into(), "41c7f02".into()],
        from: "master".into(),
        message: "Merge branch 'master'".into(),
        conflicted,
    })
}

/// Tarkka's stashes, newest first: two on its branch, then one on a linked worktree's branch
/// and one made outside Tarkka, which Git named after its commit.
pub fn stashes() -> Vec<Stash> {
    let stash = |sha: &str, branch: &str, message: &str, seconds| Stash {
        sha: sha.to_string().into(),
        branch: Some(branch.to_string().into()),
        message: message.to_string().into(),
        made: as_of() - Duration::from_secs(seconds),
    };
    vec![
        stash(
            "57a5c0de1",
            "feat/command-palette",
            "palette.rs, row.rs and 3 more",
            12 * MINUTE,
        ),
        stash("57a5c0de2", "feat/command-palette", "design.md", DAY),
        stash(
            "57a5c0de3",
            "fix/gutter-icons",
            "gutter.rs, icon.rs",
            3 * DAY,
        ),
        stash(
            "57a5c0de4",
            "master",
            "6284693 feat: add projects, worktrees",
            2 * WEEK,
        ),
    ]
}

/// The sample projects with nothing changed in any worktree.
pub fn clean_projects() -> Projects {
    projects_on(FakeGit::clean())
}

/// The sample projects with each main worktree's changes still being read.
pub fn loading_projects(cx: &mut App) -> Projects {
    let mut projects = projects_on(FakeGit::default());
    for (repository, _) in repositories() {
        projects.insert_changes(&repository.root, Load::Loading, cx);
    }
    projects
}

/// The sample projects, where Git fails `read`.
pub fn failing_projects(read: FailingRead) -> Projects {
    projects_on(FakeGit::failing(read))
}

/// Every sample repository, which the sample projects trust so their servers start.
pub fn trusted() -> TrustedRepositories {
    trusting_each(&repositories())
}

fn trusting_each(repositories: &[(Repository, SystemTime)]) -> TrustedRepositories {
    TrustedRepositories::new(repositories.iter().map(|(repository, _)| {
        let key = trust_key(&repository.root.to_string_lossy());
        (repository.root.clone(), key)
    }))
}

/// The trust key the sample repository at `root` keeps in its Git config.
pub fn trust_key(root: &str) -> String {
    format!("trust key of {root}")
}

/// The sample projects, reading through `git`, with every sample repository trusted. Trust needs
/// the key a project's repository keeps, so a worktree no project holds is never trusted.
pub fn trusting(git: Arc<FakeGit>) -> Projects {
    opened(git, &repositories())
}

/// `repositories`, each trusted and opened when it says, reading through `git`.
fn opened(git: Arc<FakeGit>, repositories: &[(Repository, SystemTime)]) -> Projects {
    let mut projects = Projects::new(git.clone());
    projects.insert_trusted(trusting_each(repositories));
    for (repository, opened) in repositories {
        // As `git` reads it, so a checked-out branch's upstream agrees with its changes.
        let read = git.repository(&repository.root, Trust::Trusted);
        projects.add(read.unwrap_or_else(|_| repository.clone()), *opened);
    }
    projects
}

fn projects_on(git: FakeGit) -> Projects {
    let mut projects = trusting(Arc::new(git));
    projects.as_of = Some(as_of());
    projects
}

/// The time the samples are as of, which the projects' and notices' clocks read in place of the
/// real one so that mocks draw the same every time.
pub fn as_of() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// The sample repositories in `ProjectId` order, each with when it was last opened.
fn repositories() -> Vec<(Repository, SystemTime)> {
    let ago = |seconds: u64| as_of() - Duration::from_secs(seconds);
    let at_head = |path: &str, head, changed| Worktree {
        path: path.into(),
        head,
        last_change: ago(changed),
        // `FakeGit` counts both when it reads the repository.
        uncommitted: 0,
        commits_only_here: 0,
    };
    let worktree = |path: &str, branch: &str, changed| {
        at_head(path, Head::Branch(branch.to_owned().into()), changed)
    };
    let branch = |name: &str, committed| Branch {
        name: name.to_string().into(),
        last_commit: ago(committed),
        upstream: None,
    };
    let tracking = |name: &str, committed, upstream| Branch {
        upstream: Some(upstream),
        ..branch(name, committed)
    };
    let counts = |ahead, behind| Tracking::Counts { ahead, behind };
    let remote = |remote: &str, branches: &[(&str, u64)]| -> Vec<RemoteBranch> {
        let branch = |&(name, committed)| RemoteBranch::new(remote, name, ago(committed));
        branches.iter().map(branch).collect()
    };
    let repository = |root: &str, worktrees, branches, remote_branches, opened| {
        let repository = Repository {
            root: root.into(),
            worktrees,
            branches,
            remote_branches,
            identity: Identity {
                first_commits: vec![format!("first commit of {root}")],
                ..Identity::default()
            },
            trust_key: Some(trust_key(root)),
        };
        (repository, ago(opened))
    };

    let on_github = |(mut repository, opened): (Repository, _)| {
        repository.identity.remotes = vec!["github.com/tarkka/tarkka".into()];
        (repository, opened)
    };

    vec![
        on_github(repository(
            "~/Projects/tarkka",
            vec![
                worktree("~/Projects/tarkka", "feat/command-palette", 3 * HOUR),
                worktree(
                    "~/Projects/tarkka-wt/palette-scopes",
                    "feat/palette-scopes",
                    4 * MINUTE,
                ),
                worktree(
                    "~/Projects/tarkka-wt/fuzzy-ranking",
                    "fix/fuzzy-ranking",
                    11 * MINUTE,
                ),
                worktree(
                    "~/Projects/tarkka-wt/gutter-icons",
                    "fix/gutter-icons",
                    2 * DAY,
                ),
                at_head(
                    TARKKA_DETACHED,
                    Head::Detached("5e35ea9".into()),
                    35 * MINUTE,
                ),
            ],
            vec![
                branch("feat/command-palette", 3 * HOUR),
                tracking("master", 2 * WEEK, counts(0, 5)),
            ],
            remote(
                "origin",
                &[
                    ("master", 40 * MINUTE),
                    ("feat/command-palette", 3 * HOUR),
                    ("morgan/devtools-panel", 6 * DAY),
                ],
            ),
            2 * MINUTE,
        )),
        repository(
            HARBOR_ROOT,
            vec![
                worktree(HARBOR_ROOT, "morgan/ui-scaling", 26 * MINUTE),
                worktree(
                    "~/code/harbor-wt/settings-search",
                    "agent/settings-search",
                    HOUR + 5 * MINUTE,
                ),
                worktree(
                    "~/code/harbor-wt/tooltip-clip",
                    "fix/tooltip-clip",
                    5 * HOUR,
                ),
            ],
            vec![
                branch("morgan/ui-scaling", 26 * MINUTE),
                tracking("morgan/gui-tooltips", DAY, counts(2, 0)),
                tracking("morgan/fix-locale-fallback", 3 * DAY, counts(1, 3)),
                tracking("fix/crash-on-resize", WEEK, Tracking::Gone),
                branch("hotfix/1.8.2", 2 * WEEK),
                tracking("master", 2 * WEEK, counts(0, 12)),
            ],
            [
                remote(
                    "origin",
                    &[
                        ("master", 40 * MINUTE),
                        ("morgan/fix-locale-fallback", 2 * DAY),
                        ("morgan/gui-tooltips", 4 * DAY),
                        ("morgan/ui-scaling", 26 * MINUTE),
                        ("release/1.9", 2 * DAY),
                    ],
                ),
                remote("fork", &[("master", 3 * WEEK), ("release/1.9", 3 * WEEK)]),
                remote(
                    "team/mirror",
                    &[("release/1.9", 4 * WEEK), ("feat/offline-sync", 5 * DAY)],
                ),
            ]
            .concat(),
            26 * MINUTE,
        ),
        repository(
            "~/code/lantern",
            vec![
                worktree("~/code/lantern", "feat/thumbnail-batch", 3 * DAY),
                worktree(
                    "~/code/lantern-wt/thumbnail-manifest",
                    "agent/thumbnail-manifest",
                    48 * MINUTE,
                ),
            ],
            Vec::new(),
            Vec::new(),
            48 * MINUTE,
        ),
        repository(
            "~/code/glyph-ui",
            vec![
                worktree("~/code/glyph-ui", "main", 4 * WEEK),
                worktree("~/code/glyph-ui-wt/lint-pass", "chore/lint-pass", 2 * HOUR),
            ],
            vec![branch("feat/gpu-instancing", 3 * WEEK)],
            Vec::new(),
            2 * HOUR,
        ),
        repository(
            DOTFILES_ROOT,
            vec![worktree(DOTFILES_ROOT, "main", 6 * WEEK)],
            vec![branch(WORK_SETUP, 7 * WEEK)],
            Vec::new(),
            3 * DAY,
        ),
        repository(
            "~/src/zed",
            vec![worktree("~/src/zed", "main", 5 * WEEK)],
            Vec::new(),
            Vec::new(),
            5 * WEEK,
        ),
    ]
}
