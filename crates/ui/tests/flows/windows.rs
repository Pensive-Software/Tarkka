use std::time::Duration;

use gpui::TestAppContext;
use model::fixtures::{HARBOR, HARBOR_ROOT, TARKKA, TARKKA_ROOT};

use crate::driver::{App, Key, Window};

/// How long a launch waits before it shows a spinner.
const SLOW_LAUNCH: Duration = Duration::from_millis(300);

/// Longer than a step takes to scroll the page.
const GLIDE: Duration = Duration::from_millis(300);

/// A changed file of each sample.
const TARKKA_FILE: &str = "crates/components/src/palette.rs";
const HARBOR_FILE: &str = "src/gui/layout.rs";

#[gpui::test]
fn launch_shows_a_spinner_once_slow_then_the_worktree_it_opened(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.launch(HARBOR, HARBOR_ROOT, Duration::from_secs(1));
    assert!(!window.shows("launch-spinner"));
    window.wait(SLOW_LAUNCH);
    assert!(window.shows("launch-spinner"));
    assert!(!window.shows("project:harbor"));
    window.wait(Duration::from_secs(1));
    assert!(!window.shows("launch-spinner"));
    assert!(window.shows("project:harbor"));
}

#[gpui::test]
fn what_is_picked_while_launching_stays_shown(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.launch(HARBOR, HARBOR_ROOT, Duration::from_secs(1));
    window.press(Key::OpenSettings);
    window.wait(Duration::from_secs(1));
    assert!(window.shows("settings-page"));
    window.press(Key::Dismiss);
    assert!(!window.shows("project:harbor"));
}

#[gpui::test]
fn each_window_draws_with_its_own_projects_theme(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.project_settings(HARBOR, "theme = \"tarkka-paper\"\n");
    let mut harbor = app.open(HARBOR);
    let mut tarkka = app.open(TARKKA);
    assert_eq!(harbor.theme(), "Tarkka Paper");
    assert_eq!(tarkka.theme(), "Tarkka Dark");
    assert_eq!(harbor.theme(), "Tarkka Paper");
}

/// Harbor's window, whose rows and code are other sizes than tarkka's.
fn other_sizes(app: &mut App) -> Window {
    app.project_settings(HARBOR, "density = \"dense\"\ncode_size = 24\n");
    app.open(HARBOR)
}

#[gpui::test]
fn the_page_scrolls_to_each_step_after_a_window_with_other_sizes_draws(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let mut other = other_sizes(&mut app);
    let mut stops_at = |before_each: &mut dyn FnMut()| {
        window.click("row:palette.rs");
        window.wait(GLIDE);
        for _ in 0..3 {
            before_each();
            window.press(Key::StepForward);
            window.wait(GLIDE);
        }
        window.bounds("reading-file:row.rs").top()
    };
    let alone = stops_at(&mut || {});
    let beside = stops_at(&mut || {
        other.theme();
    });
    assert_eq!(beside, alone);
}

#[gpui::test]
fn down_goes_by_the_rows_drawn_after_a_window_with_other_sizes_draws(cx: &mut TestAppContext) {
    const DOWNS: usize = 10;
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    // Narrow enough that lines wrap.
    window.resize(520., 600.);
    let mut other = other_sizes(&mut app);
    let mut lands_on = |before_each: &mut dyn FnMut()| {
        go_to_line(&mut window, "1");
        for _ in 0..DOWNS {
            before_each();
            window.press(Key::Down);
        }
        (1..=DOWNS).find(|line| window.shows(&format!("caret-line:{line}")))
    };
    let alone = lands_on(&mut || {});
    assert!(alone.is_some(), "no line wraps");
    let beside = lands_on(&mut || {
        other.theme();
    });
    assert_eq!(beside, alone);
}

#[gpui::test]
fn leaving_a_window_saves_as_its_own_project_says(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.project_settings(TARKKA, "editor.save = \"manual\"\n");
    let mut tarkka = app.open_editor(TARKKA, "palette.rs");
    let mut harbor = app.open_changes(HARBOR);
    harbor.click("row:layout.rs");
    type_then_leave(&mut tarkka, &mut harbor);
    assert!(!app.file(TARKKA_ROOT, TARKKA_FILE).starts_with('x'));
    type_then_leave(&mut harbor, &mut tarkka);
    assert!(app.file(HARBOR_ROOT, HARBOR_FILE).starts_with('x'));
}

/// Types at the start of the file in `window`'s editor, lets `other` draw, then leaves
/// `window` for another app.
fn type_then_leave(window: &mut Window, other: &mut Window) {
    window.activate();
    go_to_line(window, "1");
    window.type_text("x");
    other.theme();
    window.deactivate();
}

#[gpui::test]
fn open_folder_on_a_linked_worktree_shows_that_worktree(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenFolder);
    window.pick_folder("~/code/harbor-wt/tooltip-clip");
    assert!(window.shows("project:harbor"));
    assert!(window.shows("branch:fix/tooltip-clip"));
}

#[gpui::test]
fn ctrl_g_goes_to_the_line_typed_in_the_palette(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.press(Key::GoToLine);
    assert!(window.shows("keyword:line:"));
    window.type_text("12");
    window.press(Key::Confirm);
    assert!(!window.shows("palette"));
    assert!(window.shows("caret-line:12"));

    // A number past the end goes to the last line, and `:` in the palette sets the keyword too.
    let last = app.file(TARKKA_ROOT, TARKKA_FILE).split('\n').count();
    window.press(Key::OpenPalette);
    window.type_text(":99999");
    window.press(Key::Confirm);
    assert!(window.shows(&format!("caret-line:{last}")));
}

#[gpui::test]
fn a_line_that_isnt_a_number_keeps_the_palette_open(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("rail:Changes");
    go_to_line(&mut window, "twelve");
    assert!(window.shows("palette"));
}

fn go_to_line(window: &mut Window, line: &str) {
    window.press(Key::GoToLine);
    window.type_text(line);
    window.press(Key::Confirm);
}

#[gpui::test]
fn equals_zooms_in_and_zero_resets(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    let at_100 = window.text_size();
    window.press(Key::ZoomIn);
    window.press(Key::ZoomIn);
    let zoomed_in = window.text_size();
    assert!(zoomed_in > at_100);
    window.press(Key::ZoomOut);
    assert!(window.text_size() < zoomed_in);
    window.press(Key::ResetZoom);
    assert_eq!(window.text_size(), at_100);
}
