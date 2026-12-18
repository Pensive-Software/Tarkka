//! The set-up, windows and input that ui's tests share.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    AppContext, Entity, Focusable, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point,
};
use model::{
    Projects,
    fixtures::{self, FakeGit},
};

use crate::{
    project::{Panel, ProjectView},
    root::Tarkka,
    settings::SettingsView,
};

/// The theme, keys and settings, set up as the app sets them up.
pub(crate) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        crate::init(cx);
    });
}

/// A window on the sample tarkka project's Changes panel, laid out and idle.
pub(crate) fn tarkka_window(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
    init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    tarkka_window_on(projects, cx)
}

/// [`tarkka_window`] on `projects`, set up as the caller wants them.
pub(crate) fn tarkka_window_on(
    projects: Entity<Projects>,
    cx: &mut TestAppContext,
) -> (Entity<Tarkka>, &mut VisualTestContext) {
    let (view, cx) =
        cx.add_window_view(|window, cx| Tarkka::new(projects, Some(fixtures::TARKKA), window, cx));
    show_changes(&view, cx);
    cx.run_until_parked();
    (view, cx)
}

/// Shows the Changes panel of the project `tarkka` shows, as most tests of a window start.
pub(crate) fn show_changes(tarkka: &Entity<Tarkka>, cx: &mut VisualTestContext) {
    tarkka.update(cx, |tarkka, cx| {
        let project = tarkka.project_view().expect("the window shows a project");
        project.update(cx, |project, cx| project.show_panel(Panel::Changes, cx));
    });
}

/// Settings in a window of their own, opened from the sample tarkka project in `projects`.
pub(crate) fn settings_window(
    projects: Entity<Projects>,
    cx: &mut TestAppContext,
) -> (Entity<SettingsView>, &mut VisualTestContext) {
    let project = Some((fixtures::TARKKA.0, "tarkka".into()));
    let (view, cx) = cx.add_window_view(|_, cx| SettingsView::new(project, projects, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

/// Lets `duration` pass a frame at a time, as a 120 Hz display would draw it. Tests have no
/// display, so nothing waiting for the next frame runs without this.
pub(crate) fn run_frames(cx: &mut VisualTestContext, duration: Duration) {
    const FRAME: Duration = Duration::from_micros(8_333);
    let mut passed = Duration::ZERO;
    while passed < duration {
        let frame = FRAME.min(duration - passed);
        cx.executor().advance_clock(frame);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        passed += frame;
    }
}

/// `gpui::px` for tests, which click, scroll and size windows in window pixels.
#[expect(clippy::disallowed_methods, reason = "tests work in window pixels")]
pub(crate) const fn px(pixels: f32) -> Pixels {
    gpui::px(pixels)
}

/// Moves the pointer to `position` and clicks there.
pub(crate) fn click(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.simulate_click(position, Modifiers::none());
}

/// Presses at `from`, drags to `to` and lets go there.
pub(crate) fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    pick_up(cx, from);
    drop_at(cx, to);
}

/// Presses at `at` and drags far enough to pick up what's there.
pub(crate) fn pick_up(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    let past = at + point(px(5.), px(0.));
    cx.simulate_mouse_move(past, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// Drags what's picked up to `at` and lets go there.
pub(crate) fn drop_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// `key` with the platform's main modifier, Cmd on macOS and Ctrl elsewhere, as the app's
/// `secondary-` bindings read it.
pub(crate) fn secondary(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

/// `key` with the platform's word modifier, Alt on macOS and Ctrl elsewhere, as the text-editing
/// word keys read it.
pub(crate) fn word(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "alt"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

/// A window on the view of the sample worktree at `root`, showing the Changes panel, in a
/// repository that's trusted, so the view can change it.
pub(crate) async fn project_window(
    root: PathBuf,
    cx: &mut TestAppContext,
) -> (
    Entity<ProjectView>,
    Entity<Projects>,
    &mut VisualTestContext,
) {
    let (view, projects, _, cx) = project_window_on(FakeGit::default(), root, cx).await;
    (view, projects, cx)
}

/// A project's view in a window, with the projects and the fake Git behind it.
pub(crate) type ProjectWindow<'a> = (
    Entity<ProjectView>,
    Entity<Projects>,
    Arc<FakeGit>,
    &'a mut VisualTestContext,
);

/// [`project_window`] reading `git`.
pub(crate) async fn project_window_on(
    git: FakeGit,
    root: impl Into<PathBuf>,
    cx: &mut TestAppContext,
) -> ProjectWindow<'_> {
    init(cx);
    let (git, root) = (Arc::new(git), root.into());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let open = projects.update(cx, |projects, cx| projects.open(root.clone(), cx));
    let project = open.await.unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = ProjectView::new(projects.clone(), project, root, window, cx);
        view.show_panel(Panel::Changes, cx);
        view
    });
    cx.run_until_parked();
    (view, projects, git, cx)
}
