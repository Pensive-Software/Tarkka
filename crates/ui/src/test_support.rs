//! The set-up, windows and input that ui's tests share.

use std::{sync::Arc, time::Duration};

use gpui::{AppContext, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext};
use model::{
    Projects,
    fixtures::{self, FakeGit},
};

use crate::{project::ProjectView, root::Tarkka};

/// The theme, keys and settings, set up as the app sets them up.
pub(crate) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        crate::init(cx);
    });
}

/// A window on the sample tarkka project, laid out and idle.
pub(crate) fn tarkka_window(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
    init(cx);
    let projects = cx.new(|_| fixtures::projects());
    let (view, cx) =
        cx.add_window_view(|window, cx| Tarkka::new(projects, Some(fixtures::TARKKA), window, cx));
    cx.run_until_parked();
    (view, cx)
}

/// A project's view in a window, with the projects and the fake Git behind it.
pub(crate) type ProjectWindow<'a> = (
    Entity<ProjectView>,
    Entity<Projects>,
    Arc<FakeGit>,
    &'a mut VisualTestContext,
);

/// A window on the sample project at `root`, which `git` reads, laid out and idle. It's
/// trusted, so tests can stage, commit and push.
pub(crate) async fn project_window<'a>(
    git: FakeGit,
    root: &str,
    cx: &'a mut TestAppContext,
) -> ProjectWindow<'a> {
    init(cx);
    let git = Arc::new(git);
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let open = projects.update(cx, |projects, cx| projects.open(root.into(), cx));
    let project = open.await.unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| {
        ProjectView::new(projects.clone(), project, root.into(), window, cx)
    });
    cx.run_until_parked();
    (view, projects, git, cx)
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

/// Moves the pointer to `position` and clicks there.
pub(crate) fn click(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.simulate_click(position, Modifiers::none());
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
