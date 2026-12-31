//! Where Tarkka's windows open, and the sizes they open and shrink to.

use std::path::PathBuf;

use components::TitleBar;
use gpui::{
    App, Bounds, DisplayId, Entity, Pixels, Result, Size, Task, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowHandle, WindowOptions, prelude::*, px, size,
};
use model::{ProjectId, Projects};

use super::Tarkka;

/// The share of a display's usable area that a windowed window takes.
const WINDOWED_SHARE: f32 = 0.75;
/// The windowed size when GPUI reports no display.
#[expect(
    clippy::disallowed_methods,
    reason = "window sizes are in window pixels"
)]
const FALLBACK_SIZE: Size<Pixels> = size(px(1280.), px(800.));
/// The smallest a window can be resized to.
#[expect(
    clippy::disallowed_methods,
    reason = "window sizes are in window pixels"
)]
const MIN_SIZE: Size<Pixels> = size(px(720.), px(480.));

/// Opens the app's first window, on what `opening` resolves to, as [`Tarkka::launching`] does.
#[expect(
    clippy::disallowed_methods,
    reason = "the app opens its first window here"
)]
pub fn open_window(
    projects: Entity<Projects>,
    opening: Task<Option<(ProjectId, PathBuf)>>,
    cx: &mut App,
) {
    let opened = cx.open_window(
        window_options(first_window_bounds(cx)),
        move |window, cx| cx.new(|cx| Tarkka::launching(projects, opening, window, cx)),
    );
    expect_window(opened, cx);
}

/// Opens a window on `project`, with Settings open in it if `settings`. It opens windowed on
/// `window`'s display, so it doesn't hide the window it was opened from.
pub(super) fn open_beside(
    window: &Window,
    projects: Entity<Projects>,
    project: Option<ProjectId>,
    worktree: Option<PathBuf>,
    settings: bool,
    cx: &mut App,
) {
    let bounds = WindowBounds::Windowed(windowed_bounds(window.display(cx).map(|d| d.id()), cx));
    open_with(projects, project, worktree, settings, bounds, cx);
}

/// The first window fills the screen, and un-maximizing it gives the windowed size.
pub(crate) fn first_window_bounds(cx: &App) -> WindowBounds {
    WindowBounds::Maximized(windowed_bounds(None, cx))
}

/// A window centered on `display`, sized as a share of it. With no display given it uses the
/// primary one, or the first GPUI knows, since Wayland reports no primary display.
fn windowed_bounds(display: Option<DisplayId>, cx: &App) -> Bounds<Pixels> {
    let display = display
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display())
        .or_else(|| cx.displays().into_iter().next());
    let size = display
        .as_ref()
        .map_or(FALLBACK_SIZE, |display| {
            display
                .visible_bounds()
                .size
                .map(|side| side * WINDOWED_SHARE)
        })
        .max(&MIN_SIZE);
    Bounds::centered(display.map(|display| display.id()), size, cx)
}

pub(crate) fn window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(MIN_SIZE),
        titlebar: Some(TitlebarOptions {
            title: Some("Tarkka".into()),
            appears_transparent: true,
            traffic_light_position: Some(TitleBar::TRAFFIC_LIGHTS),
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("tarkka".into()),
        icon: Some(assets::app_icon()),
        // A page that Tarkka is part of has the keyboard itself, so its frame never counts as active.
        #[cfg(target_family = "wasm")]
        inactive_frame_interval: None,
        ..Default::default()
    }
}

/// Panics if `opened` fails, since the app has no other way to say so.
pub(crate) fn expect_window(opened: Task<Result<WindowHandle<Tarkka>>>, cx: &App) {
    cx.spawn(async move |_| {
        opened.await.expect("failed to open a window");
    })
    .detach();
}

/// Opens a window at `bounds` on `project` or the landing screen, with Settings open in it if
/// `settings`.
#[expect(
    clippy::disallowed_methods,
    reason = "the app opens its other windows here"
)]
fn open_with(
    projects: Entity<Projects>,
    project: Option<ProjectId>,
    worktree: Option<PathBuf>,
    settings: bool,
    bounds: WindowBounds,
    cx: &mut App,
) {
    let opened = cx.open_window(window_options(bounds), move |window, cx| {
        cx.new(|cx| {
            let mut tarkka = Tarkka::new(projects, project, window, cx);
            if let (Some(project), Some(worktree)) = (project, worktree) {
                tarkka.show_worktree(project, worktree, window, cx);
            }
            if settings {
                tarkka.open_settings(window, cx);
            }
            tarkka
        })
    });
    expect_window(opened, cx);
}
