//! The app a flow starts: the sample projects, the fake Git behind them, and the windows it opens.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{AppContext as _, Entity, Global, TestAppContext, VisualTestContext};
use model::{
    Changes, Desktop, Earlier, FileChange, FileKey, FileManager, GitBackend as _, OpenTab,
    OpenTabs, ProjectId, Projects, PullRequestLists, Repository, Runs, ServerItem, Source, TabRow,
    Terminals, Trust, TrustedRepositories, Updates, Version,
    fixtures::{self, FakeForge, FakeGit, FakeLanguageServers, FakePty, FakeRecent, FakeUpdates},
};
use ui::Tarkka;

use super::Window;

/// What the file manager was last asked to show.
#[derive(Default)]
pub(super) struct InFileManager(pub RefCell<Option<PathBuf>>);

impl Global for InFileManager {}

pub struct App {
    cx: TestAppContext,
    /// The Git the projects read, unless they came from a fixture that keeps its own.
    git: Option<Arc<FakeGit>>,
    projects: Entity<Projects>,
    /// Whether the windows' input waits for what it starts, which [`Self::before_git_answers`]
    /// turns off.
    waits: Rc<Cell<bool>>,
    /// What runs the terminals' shells, once [`Self::with_shell`] gives them one.
    shells: Option<Arc<FakePty>>,
    /// What runs the run configurations' commands, given with the shells.
    commands: Option<Arc<FakePty>>,
}

impl App {
    /// The sample projects, every one trusted.
    pub fn new(cx: &mut TestAppContext) -> Self {
        Self::on_git(FakeGit::default(), cx)
    }

    /// The sample projects as `git` has them, every one trusted.
    pub fn on_git(git: FakeGit, cx: &mut TestAppContext) -> Self {
        init(cx);
        let git = Arc::new(git);
        let projects = cx.new(|_| fixtures::trusting(git.clone()));
        Self::of(projects, Some(git), cx)
    }

    /// The sample Git with no projects read yet, before Tarkka knows which repositories the user
    /// trusts. [`Self::open_repository`] reads one.
    pub fn before_trust_is_known(cx: &mut TestAppContext) -> Self {
        init(cx);
        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|_| Projects::new(git.clone()));
        Self::of(projects, Some(git), cx)
    }

    /// The projects `fixture` makes. Its Git is its own, so [`Self::repository`] can't read it.
    pub fn on_fixture(
        fixture: impl FnOnce(&mut gpui::App) -> Projects,
        cx: &mut TestAppContext,
    ) -> Self {
        init(cx);
        let projects = cx.new(|cx| fixture(cx));
        Self::of(projects, None, cx)
    }

    /// Keeps the tabs open in `recent` from now on, which another app given it reads at launch.
    pub fn remembering_in(mut self, recent: &Arc<FakeRecent>) -> Self {
        let recent = recent.clone();
        let launching = self.projects.update(&mut self.cx, |projects, cx| {
            projects.launch(Some(recent), Vec::new(), cx)
        });
        self.cx.run_until_parked();
        drop(launching);
        self
    }

    fn of(projects: Entity<Projects>, git: Option<Arc<FakeGit>>, cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            ui::follow_base_branches(projects.clone(), cx);
            ui::save_on_quit(projects.clone(), cx);
        });
        Self {
            cx: cx.clone(),
            git,
            projects,
            waits: Rc::new(Cell::new(true)),
            shells: None,
            commands: None,
        }
    }

    /// Forgets which repositories the user trusts, as when the list arrives after the projects.
    pub fn trust_none(&mut self) {
        self.projects.update(&mut self.cx, |projects, cx| {
            projects.set_trusted_repositories(TrustedRepositories::default(), cx)
        });
        self.cx.run_until_parked();
    }

    /// Gives terminals and runs the sample shell, which the browser build doesn't have, and
    /// declares the terminal's settings, as the app does where a shell runs.
    pub fn with_shell(self) -> Self {
        self.with_shell_on(FakePty::default())
    }

    /// [`Self::with_shell`], where `shells` runs the terminals.
    pub fn with_shell_on(mut self, shells: FakePty) -> Self {
        let shells = Arc::new(shells);
        self.shells = Some(shells.clone());
        let commands = Arc::new(FakePty::default());
        self.commands = Some(commands.clone());
        self.cx.update(|cx| {
            ui::declare_terminal_settings(cx);
            let terminals = cx.new(|_| Terminals::new(Some(shells)));
            Terminals::set_global(terminals, cx);
            let runs = cx.new(|_| Runs::new(Some(commands)));
            Runs::set_global(runs, cx);
        });
        self
    }

    /// Has `updates` say what's newer, and looks there for the first time.
    pub fn with_updates(mut self, updates: Arc<FakeUpdates>) -> Self {
        let updates = self.cx.update(|cx| {
            ui::declare_update_settings(cx);
            let updates = cx.new(|_| Updates::new(Some(updates)));
            Updates::set_global(updates.clone(), cx);
            updates
        });
        updates.update(&mut self.cx, |updates, cx| updates.check(cx));
        self.cx.run_until_parked();
        self
    }

    /// Has pull requests read from the sample forge, which the desktop app doesn't have yet.
    pub fn with_forge(self, forge: Arc<FakeForge>) -> Self {
        self.cx.update(|cx| {
            let lists = cx.new(|_| PullRequestLists::new(Some(forge)));
            PullRequestLists::set_global(lists, cx);
        });
        self
    }

    /// Waiting moves timers but not the time that Tarkka reads.
    pub fn set_time(&mut self, now: SystemTime) {
        let projects = &self.projects;
        (self.cx).update(|cx| projects.update(cx, |projects, _| projects.as_of = Some(now)));
    }

    /// Has the sample language servers analyze files.
    pub fn with_language_servers(mut self) -> Self {
        self.projects.update(&mut self.cx, |projects, cx| {
            projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
        });
        self
    }

    /// Has the sample server `provider` show `items` in the title bar for `worktree`.
    pub fn show_server_items(&mut self, worktree: &str, provider: &str, items: Vec<ServerItem>) {
        self.projects.update(&mut self.cx, |projects, cx| {
            projects.show_language_server_items(Path::new(worktree), provider, items, cx)
        });
        self.cx.run_until_parked();
    }

    /// The language server the uncommitted file at `path` in `worktree` is in, while something
    /// has it open.
    pub fn language_server(&mut self, worktree: &str, path: &str) -> Option<String> {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.into(),
        };
        self.projects.update(&mut self.cx, |projects, cx| {
            let state = projects.worktree(Path::new(worktree), cx);
            let document = state.read(cx).document(&key).expect("the file is open");
            document.read(cx).language_server().map(str::to_owned)
        })
    }

    /// Whether the uncommitted file at `path` in `worktree` is read and open.
    pub fn has_open(&mut self, worktree: &str, path: &str) -> bool {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.into(),
        };
        self.projects.update(&mut self.cx, |projects, cx| {
            let state = projects.worktree(Path::new(worktree), cx);
            state.read(cx).document(&key).is_some()
        })
    }

    /// Reads `source` as the user's settings file.
    pub fn user_settings(&mut self, source: &str) {
        self.load_settings(|cx| settings::Settings::load(source, cx));
    }

    /// Reads `source` as the settings file `project` keeps in its repository.
    pub fn project_settings(&mut self, project: ProjectId, source: &str) {
        self.load_settings(|cx| settings::Settings::load_project(project, source, cx));
    }

    /// Loads a settings file with `load`, then applies it and draws every window again, as the
    /// app does when one changes.
    fn load_settings(&mut self, load: impl FnOnce(&mut gpui::App) -> Vec<String>) {
        self.cx.update(|cx| {
            let problems = load(cx);
            assert!(
                problems.is_empty(),
                "the settings have problems: {problems:?}"
            );
            theme::apply(cx);
            cx.refresh_windows();
        });
        self.cx.run_until_parked();
    }

    /// Opens Git's repository at `root` as a project, as Open Folder would.
    pub async fn open_repository(&mut self, root: &str) -> ProjectId {
        let opening = self.projects.update(&mut self.cx, |projects, cx| {
            projects.open(PathBuf::from(root), cx)
        });
        let (project, _) = opening.await.expect("the repository opens");
        project
    }

    /// Has `files` open in `worktree`, the last one shown, as the launch before left them.
    pub fn left_open(&mut self, worktree: &str, files: &[&str]) {
        let tabs = OpenTabs {
            first: TabRow {
                tabs: (files.iter())
                    .map(|file| OpenTab::File(file.into()))
                    .collect(),
                selected: Some(files.len() - 1),
                ..TabRow::default()
            },
            ..OpenTabs::default()
        };
        self.projects.update(&mut self.cx, |projects, cx| {
            projects.remember_tabs(Path::new(worktree), tabs, cx)
        });
    }

    /// A window on `project`, laid out and idle.
    pub fn open(&mut self, project: ProjectId) -> Window {
        self.open_window(Some(project))
    }

    /// A window on `project` that the user is looking at, showing its Changes panel.
    pub fn open_changes(&mut self, project: ProjectId) -> Window {
        let mut window = self.open(project);
        window.activate();
        window.click("rail:Changes");
        window
    }

    /// A window on `project` that the user is looking at, showing its Changes panel and the file
    /// `name` in the editor, in the only tab.
    pub fn open_editor(&mut self, project: ProjectId, name: &str) -> Window {
        let mut window = self.open(project);
        window.activate();
        window.open_in_editor(name);
        window
    }

    pub fn open_landing(&mut self) -> Window {
        self.open_window(None)
    }

    /// The app's first window, which shows `worktree` of `project` once `takes` has passed, as
    /// a launch that reopens what was open last.
    pub fn launch(&mut self, project: ProjectId, worktree: &str, takes: Duration) -> Window {
        let executor = self.cx.executor();
        let worktree = PathBuf::from(worktree);
        let opening = self.cx.executor().spawn(async move {
            executor.timer(takes).await;
            Some((project, worktree))
        });
        let projects = self.projects.clone();
        #[expect(
            clippy::disallowed_methods,
            reason = "flows are where tests build the whole app"
        )]
        let window = self
            .cx
            .add_window(|window, cx| Tarkka::launching(projects, opening, window, cx));
        self.window(window.into())
    }

    /// The demo's window on the mock whose id is `mock`, or why it didn't open.
    #[cfg(feature = "mocks")]
    pub fn open_demo(&mut self, mock: &str) -> Result<Window, String> {
        // GPUI's test windows can't maximize, so the demo opens windowed.
        let size = gpui::size(super::px(960.), super::px(640.));
        let projects = self.projects.clone();
        self.cx
            .update(|cx| ui::open_demo_window(projects, Some(mock), Some(size), cx))?;
        self.cx.run_until_parked();
        let window = self
            .cx
            .windows()
            .last()
            .copied()
            .expect("the demo's window");
        Ok(self.window(window))
    }

    fn open_window(&mut self, project: Option<ProjectId>) -> Window {
        let projects = self.projects.clone();
        #[expect(
            clippy::disallowed_methods,
            reason = "flows are where tests build the whole app"
        )]
        let window = self
            .cx
            .add_window(|window, cx| Tarkka::new(projects, project, window, cx));
        self.window(window.into())
    }

    fn window(&mut self, window: gpui::AnyWindowHandle) -> Window {
        let cx = VisualTestContext::from_window(window, &self.cx);
        cx.run_until_parked();
        Window::new(cx, self.waits.clone())
    }

    /// Does `act` faster than Git answers: input in any window doesn't wait for the Git calls or
    /// timers it starts, which run once `act` is done.
    pub fn before_git_answers(&mut self, act: impl FnOnce()) {
        self.waits.set(false);
        act();
        self.waits.set(true);
        self.cx.run_until_parked();
    }

    /// Does `act` while Git is busy, with time passing as it does.
    pub fn while_git_is_slow(&mut self, act: impl FnOnce()) {
        let projects = self.projects.clone();
        let hold = projects.update(&mut self.cx, |projects, cx| projects.hold_writes(cx));
        act();
        drop(hold);
        self.cx.run_until_parked();
    }

    /// Ends the app without closing a window first, as Quit in the macOS Dock does.
    pub fn quit_from_outside(&mut self) {
        self.cx.update(|cx| cx.shutdown());
    }

    /// [`Self::quit_from_outside`], before anything that `act` starts has run.
    pub fn quit_right_after(&mut self, act: impl FnOnce()) {
        self.waits.set(false);
        act();
        self.quit_from_outside();
        self.waits.set(true);
    }

    /// Changes the repositories with `act` as a command run outside Tarkka would, which a window
    /// learns of when it's next looked at.
    pub fn outside_tarkka(&mut self, act: impl FnOnce(&FakeGit)) {
        act(self.git());
        self.cx.run_until_parked();
    }

    /// The repository at `root` as Git has it now.
    pub fn repository(&self, root: &str) -> Repository {
        self.git()
            .repository(Path::new(root), Trust::Trusted)
            .expect("a sample repository")
    }

    /// `project`'s repository as the app last read it, for projects whose Git a fixture keeps.
    pub fn project_repository(&self, project: ProjectId) -> Repository {
        self.cx.read(|cx| {
            let projects = self.projects.read(cx);
            let project = projects.project(project).expect("a sample project");
            project.repository.clone()
        })
    }

    /// The changes in the worktree at `worktree` as Git has them now.
    pub fn changes(&self, worktree: &str) -> Changes {
        self.git()
            .changes(Path::new(worktree), Trust::Trusted, Earlier::up_to(0), None)
            .expect("a sample worktree")
    }

    /// The files the commit at `sha` changes in the worktree at `worktree`.
    pub fn files_in(&self, worktree: &str, sha: &str) -> Arc<[FileChange]> {
        let commit = (self.git()).commit_changes(Path::new(worktree), Trust::Trusted, sha);
        commit.expect("a sample commit").files
    }

    /// The text of `file` in the newest commit in the worktree at `worktree`.
    pub fn in_newest_commit(&self, worktree: &str, file: &str) -> String {
        let commit = self.changes(worktree).commits[0].clone();
        let files = self.files_in(worktree, &commit.sha);
        let file = files.iter().find(|it| it.path == Path::new(file));
        let file = [file.expect("the commit has the file").into()];
        let source = Source::Commit(commit.sha);
        let read = (self.git()).versions(Path::new(worktree), Trust::Trusted, &source, &file);
        let read = read.expect("a sample commit").remove(0);
        match read.expect("a file in it").new {
            Version::Text(text) => text,
            read => panic!("it isn't text: {read:?}"),
        }
    }

    pub fn branch(&self, worktree: &str) -> Option<String> {
        let repository = self.repository(worktree);
        let checked_out = repository
            .worktrees
            .iter()
            .find(|it| it.path == Path::new(worktree))?;
        Some(checked_out.head.branch()?.to_string())
    }

    /// The text of `file` in the worktree at `worktree`, as it is on disk.
    pub fn file(&self, worktree: &str, file: &str) -> String {
        match self.version(worktree, file) {
            Version::Text(text) => text,
            read => panic!("{file} isn't text on disk: {read:?}"),
        }
    }

    /// `file` in the worktree at `worktree` as it is on disk, text or not.
    pub fn version(&self, worktree: &str, file: &str) -> Version {
        let read = self.git().read_file(Path::new(worktree), Path::new(file));
        read.expect("the fake reads any file")
    }

    pub fn on_disk(&self, worktree: &str, file: &str) -> bool {
        self.version(worktree, file) != Version::Missing
    }

    /// The text on the screens of the terminals in the worktree at `worktree`, the one used last
    /// first.
    pub fn terminal_screens(&self, worktree: &str) -> Vec<String> {
        self.cx.read(|cx| {
            let terminals = Terminals::try_global(cx).expect("the app has a shell");
            let terminals = terminals.read(cx).in_worktree(Path::new(worktree));
            let screens = terminals.iter();
            screens
                .map(|terminal| terminal.read(cx).screen().contents())
                .collect()
        })
    }

    /// Types `text` in the worktree's terminals from outside the window, as if what they run went on
    /// by itself.
    pub fn type_behind(&mut self, worktree: &str, text: &str) {
        self.cx.update(|cx| {
            let terminals = Terminals::try_global(cx).expect("the app has a shell");
            let terminals = terminals.read(cx).in_worktree(Path::new(worktree)).to_vec();
            for terminal in terminals {
                terminal.update(cx, |terminal, cx| terminal.write(text.as_bytes(), cx));
            }
        });
        self.cx.run_until_parked();
    }

    pub fn shells_running(&self) -> usize {
        self.shells.as_ref().expect("the app has a shell").running()
    }

    /// How many times a run configuration's command has started.
    pub fn commands_started(&self) -> usize {
        self.commands
            .as_ref()
            .expect("the app has a shell")
            .started()
    }

    fn git(&self) -> &FakeGit {
        self.git
            .as_deref()
            .expect("a fixture's projects keep their Git to themselves")
    }
}

/// The theme, keys and settings, set up as the app sets them up, on a computer whose home folder
/// is `~`, as the samples' paths are written.
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        theme::check_reads(cx);
        ui::init(cx);
        cx.set_global(InFileManager::default());
        cx.set_global(Desktop {
            home: Some("~".into()),
            file_manager: Some(FileManager::new("Finder", |path, cx| {
                cx.global::<InFileManager>().0.replace(Some(path.into()));
            })),
            ..Desktop::default()
        });
    });
}
