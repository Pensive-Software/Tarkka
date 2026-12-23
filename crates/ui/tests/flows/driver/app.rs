//! The app a flow starts: the sample projects, the fake Git behind them, and the windows it opens.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use model::{
    Changes, Desktop, Earlier, FileKey, GitBackend as _, ProjectId, Projects, Repository,
    ReviewBackend as _, Runs, Source, Terminals, Trust, TrustedRepositories, Version,
    fixtures::{self, FakeGit, FakeLanguageServers, FakePty, FakeReviews},
};
use ui::Tarkka;

use super::Window;

pub struct App {
    cx: TestAppContext,
    /// The Git the projects read, unless they came from a fixture that keeps its own.
    git: Option<Arc<FakeGit>>,
    projects: Entity<Projects>,
    /// Where comments and read marks are saved, which [`Self::restart`] leaves as it is.
    reviews: Arc<FakeReviews>,
    /// Whether the windows' input waits for what it starts, which [`Self::before_git_answers`]
    /// turns off.
    waits: Rc<Cell<bool>>,
    /// What runs the terminals' shells, once [`Self::with_shell`] gives them one.
    shells: Option<Arc<FakePty>>,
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

    fn of(projects: Entity<Projects>, git: Option<Arc<FakeGit>>, cx: &mut TestAppContext) -> Self {
        let reviews = Arc::new(FakeReviews::default());
        projects.update(cx, |projects, cx| {
            projects.save_reviews_in(reviews.clone(), cx)
        });
        Self {
            cx: cx.clone(),
            git,
            projects,
            reviews,
            waits: Rc::new(Cell::new(true)),
            shells: None,
        }
    }

    /// Quits, which closes every window, and starts again on what's on disk.
    pub fn restart(&mut self) {
        self.cx.update(|cx| cx.shutdown());
        let git = self.git.clone().expect("a fixture keeps its Git to itself");
        let reviews = self.reviews.clone();
        self.projects = self.cx.new(|cx| {
            let mut projects = fixtures::trusting(git);
            projects.save_reviews_in(reviews, cx);
            projects
        });
        self.cx.run_until_parked();
    }

    /// Has saving and reading comments and read marks fail from now on, or work again.
    pub fn fail_reviews(&mut self, fails: bool) {
        self.reviews.fail(fails);
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "reviews are saved by the real clock"
    )]
    pub fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    /// Forgets what was read on each page not opened since `then`, as Tarkka does when it starts.
    pub fn forget_reviews(&mut self, then: SystemTime) {
        self.reviews.forget_read(then).unwrap();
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
    pub fn with_shell(mut self) -> Self {
        let shells = Arc::new(FakePty::default());
        self.shells = Some(shells.clone());
        self.cx.update(|cx| {
            ui::declare_terminal_settings(cx);
            let terminals = cx.new(|_| Terminals::new(Some(shells)));
            Terminals::set_global(terminals, cx);
            let runs = cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))));
            Runs::set_global(runs, cx);
        });
        self
    }

    /// Has the sample language servers analyze files.
    pub fn with_language_servers(mut self) -> Self {
        self.projects.update(&mut self.cx, |projects, cx| {
            projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
        });
        self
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

    /// Reads `source` as the user's settings file.
    pub fn user_settings(&mut self, source: &str) {
        self.load_settings(|cx| settings::Settings::load(source, cx));
    }

    /// Reads `source` as the settings file `project` keeps in its repository.
    pub fn project_settings(&mut self, project: ProjectId, source: &str) {
        self.load_settings(|cx| settings::Settings::load_project(project.0, source, cx));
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
        opening.await.expect("the repository opens")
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

    /// A window with no project, on the landing screen.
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

    /// The branch checked out in the worktree at `worktree`, as Git has it now.
    pub fn branch(&self, worktree: &str) -> Option<String> {
        let repository = self.repository(worktree);
        let checked_out = repository
            .worktrees
            .iter()
            .find(|it| it.path == Path::new(worktree))?;
        Some(checked_out.branch.as_ref()?.to_string())
    }

    /// The text of `file` in the worktree at `worktree`, as it is on disk.
    pub fn file(&self, worktree: &str, file: &str) -> String {
        match self.git().read_file(Path::new(worktree), Path::new(file)) {
            Ok(Version::Text(text)) => text,
            read => panic!("{file} isn't text on disk: {read:?}"),
        }
    }

    /// Whether `file` is on disk in the worktree at `worktree`.
    pub fn on_disk(&self, worktree: &str, file: &str) -> bool {
        let read = self.git().read_file(Path::new(worktree), Path::new(file));
        !matches!(read, Ok(Version::Missing))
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

    /// How many terminals' shells are running, started and not yet ended.
    pub fn shells_running(&self) -> usize {
        self.shells.as_ref().expect("the app has a shell").running()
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
        ui::init(cx);
        cx.set_global(Desktop {
            home: Some("~".into()),
            ..Desktop::default()
        });
    });
}
