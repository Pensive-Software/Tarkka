//! A Tarkka window on the sample projects that a journey drives with keys and clicks, and the
//! fake Git behind it.

use std::{path::Path, sync::Arc};

use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
use model::{
    Changes, Earlier, GitBackend as _, ProjectId, Repository, Trust, TrustedRepositories,
    fixtures::{self, FakeGit},
};
use ui::Tarkka;

pub struct Window<'a> {
    cx: &'a mut VisualTestContext,
    git: Arc<FakeGit>,
}

impl<'a> Window<'a> {
    /// A window on `project`, with every sample repository trusted.
    pub fn open(project: ProjectId, cx: &'a mut TestAppContext) -> Self {
        Self::open_with(project, true, cx)
    }

    /// A window on `project` in a Tarkka that trusts no repository, so the window asks.
    pub fn open_untrusted(project: ProjectId, cx: &'a mut TestAppContext) -> Self {
        Self::open_with(project, false, cx)
    }

    fn open_with(project: ProjectId, trusted: bool, cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            theme::init(cx);
            ui::init(cx);
        });
        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|cx| {
            let mut projects = fixtures::trusting(git.clone());
            if !trusted {
                projects.set_trusted_repositories(TrustedRepositories::default(), cx);
            }
            projects
        });
        let (_, cx) =
            cx.add_window_view(|window, cx| Tarkka::new(projects, Some(project), window, cx));
        cx.run_until_parked();
        Self { cx, git }
    }

    /// Presses each keystroke in `keys`, separated by spaces, as a key binding writes them.
    /// `secondary-` is Cmd on macOS and Ctrl elsewhere, as the app's bindings read it.
    pub fn press(&mut self, keys: &str) {
        let main = if cfg!(target_os = "macos") {
            "cmd-"
        } else {
            "ctrl-"
        };
        self.cx
            .simulate_keystrokes(&keys.replace("secondary-", main));
        self.cx.run_until_parked();
    }

    /// Types `text` into whatever has the keyboard focus.
    pub fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// Moves the pointer to the middle of the element drawn with `selector` and clicks it.
    pub fn click(&mut self, selector: &'static str) {
        let Some(bounds) = self.cx.debug_bounds(selector) else {
            panic!("nothing drawn as `{selector}` to click");
        };
        let center = bounds.center();
        self.cx.simulate_mouse_move(center, None, Modifiers::none());
        self.cx.simulate_click(center, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Whether the window draws an element with `selector`.
    pub fn shows(&mut self, selector: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(selector).is_some()
    }

    /// The repository at `root` as Git has it now.
    pub fn repository(&self, root: &str) -> Repository {
        self.git
            .repository(Path::new(root), Trust::Trusted)
            .expect("a sample repository")
    }

    /// The changes in the worktree at `worktree` as Git has them now.
    pub fn changes(&self, worktree: &str) -> Changes {
        self.git
            .changes(Path::new(worktree), Trust::Trusted, Earlier::up_to(0), None)
            .expect("a sample worktree")
    }
}
