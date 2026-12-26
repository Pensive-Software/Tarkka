use std::time::Duration;

use gpui::TestAppContext;
use model::{
    PROJECT_FILE,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window};

/// A few frames, well within the second the Run button's clock waits to draw again.
const A_FEW_FRAMES: Duration = Duration::from_millis(50);

/// The configuration of the tarkka sample that fails in the sample shell.
const FAILING: &str = "demo";

/// A window on the tarkka sample, the one the user is looking at, whose runs go to the sample
/// shell.
fn running(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open(TARKKA);
    window.activate();
    (app, window)
}

fn pick(window: &mut Window, name: &str) {
    window.click("run-pick");
    window.click(&format!("run-config:{name}"));
}

#[gpui::test]
fn run_starts_the_chosen_configuration_and_stop_stops_it(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    assert!(window.shows("run-name:tarkka"));
    assert!(!window.shows("run-log"));
    window.click("run");
    assert!(window.shows("run-restart"));
    window.click("run");
    assert!(!window.shows("run-restart"));
    assert!(window.shows("run-log"));
    assert!(!window.shows("run-failed"));
}

#[gpui::test]
fn without_a_shell_run_says_it_needs_the_desktop_app(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.click("run");
    assert!(window.shows("notice-tooltip:Running needs the desktop app"));
    assert!(!window.shows("run-log"));
}

#[gpui::test]
fn edit_in_the_run_picker_opens_settings_on_run(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("run-pick");
    window.click("run-edit");
    window.wait(Duration::from_millis(480));
    assert!(window.shows("settings-page"));
    assert!(window.shows("local-runs"));
}

/// Opens the row at `index` of the project's configurations in Settings, under Run. The sample has
/// three, then the empty row that adds one.
fn open_row(window: &mut Window, index: usize) {
    window.press(Key::OpenSettings);
    window.click("rail:Run");
    window.click(&format!("run-row-{index}"));
}

#[gpui::test]
fn tab_goes_from_a_new_configurations_name_to_its_command(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    open_row(&mut window, 3);
    window.type_text("trace");
    window.press(Key::NextField);
    window.type_text("cargo trace");
    window.press(Key::Confirm);
    let saved = app.file(TARKKA_ROOT, PROJECT_FILE);
    assert!(
        saved.contains("name = \"trace\"\ncommand = \"cargo trace\""),
        "{saved}"
    );
}

#[gpui::test]
fn shift_tab_goes_back_to_the_name_of_a_configuration_being_edited(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    open_row(&mut window, 1);
    window.press(Key::NextField);
    window.press(Key::SelectAll);
    window.type_text("cargo demo");
    window.press(Key::PreviousField);
    window.press(Key::SelectAll);
    window.type_text("samples");
    window.press(Key::Confirm);
    let saved = app.file(TARKKA_ROOT, PROJECT_FILE);
    assert!(
        saved.contains("name = \"samples\"\ncommand = \"cargo demo\""),
        "{saved}"
    );
}

#[gpui::test]
fn a_picked_configuration_stays_picked_as_others_come_and_go(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    let mut local = |names: &[&str]| {
        let text: String = names
            .iter()
            .map(|name| format!("[[run]]\nname = \"{name}\"\ncommand = \"echo {name}\"\n"))
            .collect();
        app.project_settings(TARKKA, &text);
    };
    local(&["trace", "docs", "bench"]);
    pick(&mut window, "docs");
    assert!(window.shows("run-name:docs"));

    local(&["docs", "bench"]);
    assert!(window.shows("run-name:docs"), "one above it removed");
    local(&["first", "docs", "bench"]);
    assert!(window.shows("run-name:docs"), "one added above it");
    local(&["bench"]);
    assert!(window.shows("run-name:tarkka"), "gone, so the first");
}

#[gpui::test]
fn the_run_button_shows_a_failure_as_soon_as_the_run_ends(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    pick(&mut window, FAILING);
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-failed"), "not drawn failed");
    assert!(!window.shows("run-restart"), "still drawn running");
}

#[gpui::test]
fn the_log_segment_opens_the_runs_log(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(!window.shows("log-tarkka"));
    window.click("run-log");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("log-tarkka"), "the log isn't drawn");
}

/// Opens the log of the configuration running twice, from the Run button, under `tabs`, the
/// user's setting for tabs. Closing one tab then leaves none.
fn a_log_shows_in_one_tab(tabs: &str, cx: &mut TestAppContext) {
    let (mut app, mut window) = running(cx);
    app.user_settings(&format!("editor.tabs = \"{tabs}\"\n"));
    window.click("run");
    window.click("run-log");
    window.click("run-log");
    app.user_settings("editor.tabs = \"per_file\"\n");
    window.click("close-tab:tarkka");
    assert!(!window.shows("tab:tarkka"), "it opened in a second tab");
}

#[gpui::test]
fn with_tabs_a_log_shows_in_one_tab(cx: &mut TestAppContext) {
    a_log_shows_in_one_tab("per_file", cx);
}

#[gpui::test]
fn with_tabs_off_a_log_shows_in_one_tab(cx: &mut TestAppContext) {
    a_log_shows_in_one_tab("off", cx);
}

#[gpui::test]
fn closing_a_logs_tab_leaves_its_run_going(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    window.click("run");
    window.click("run-log");
    window.click("close-tab:tarkka");
    assert!(!window.shows("log-tarkka"));
    assert!(window.shows("run-restart"), "the run stopped");
}

/// Runs the configuration that fails in the sample shell, and does `meanwhile` before it fails.
fn fail_after(app: &mut App, window: &mut Window, meanwhile: impl FnOnce(&mut Window)) {
    pick(window, FAILING);
    app.before_git_answers(|| {
        window.click("run");
        meanwhile(window);
        assert!(window.shows("run-restart"), "it failed already");
    });
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-failed"));
}

fn fail(window: &mut Window) {
    pick(window, FAILING);
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-failed"));
}

#[gpui::test]
fn a_log_opens_over_a_file_not_typed_in_since_the_run_started(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("content");
    window.type_text("typed before");
    assert!(window.focus_is_in(Area::Editor));
    fail(&mut window);
    assert!(window.shows("log-demo"));
}

#[gpui::test]
fn a_run_that_succeeds_or_is_stopped_opens_no_log(cx: &mut TestAppContext) {
    let (mut app, mut window) = running(cx);
    app.project_settings(TARKKA, "[[run]]\nname = \"hi\"\ncommand = \"echo hi\"\n");
    pick(&mut window, "hi");
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-log"), "it didn't run");
    assert!(!window.shows("tab:hi"));

    pick(&mut window, "tarkka");
    window.click("run");
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(!window.shows("run-restart"), "it didn't stop");
    assert!(!window.shows("tab:tarkka"));
}

#[gpui::test]
fn turned_off_a_failed_run_opens_no_log(cx: &mut TestAppContext) {
    let (mut app, mut window) = running(cx);
    app.user_settings("terminal.open_failed_runs = false\n");
    fail(&mut window);
    assert!(!window.shows("tab:demo"));
}

#[gpui::test]
fn a_log_opens_behind_a_file_typed_in_since_the_run_started(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("content");
    fail_after(&mut app, &mut window, |window| window.type_text("mid"));
    assert!(window.shows("tab:demo"), "no tab to find it in");
    assert!(!window.shows("log-demo"), "it covered the file");
    window.type_text("sentence");
    window.click("tab:demo");
    assert!(window.shows("log-demo"));

    // Leaving the window saves the file.
    window.deactivate();
    let saved = app.file(TARKKA_ROOT, "crates/components/src/palette.rs");
    assert!(saved.contains("midsentence"), "{saved}");
}

#[gpui::test]
fn typing_a_commit_message_goes_on_beside_a_log_that_opens(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_changes(TARKKA);
    window.activate();
    window.click("input:Commit message");
    fail_after(&mut app, &mut window, |window| window.type_text("Fix"));
    assert!(window.shows("log-demo"));
    window.type_text(" it");
    assert!(window.shows("commit-message:Fix it"));
}

#[gpui::test]
fn a_run_that_fails_again_shows_in_the_tab_it_has(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    fail(&mut window);
    window.open_in_editor("palette.rs");
    assert!(!window.shows("log-demo"));
    fail(&mut window);
    assert!(window.shows("log-demo"), "the second failure didn't show");
    window.click("close-tab:demo");
    assert!(!window.shows("tab:demo"), "it opened a second tab");
}

#[gpui::test]
fn a_log_in_the_other_half_shows_there_while_typing_goes_on(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.open_in_editor("row.rs");
    fail(&mut window);
    window.pick_in_menu("tab:demo", "Split right");
    window.click("tab:row.rs");
    window.pick_in_menu("tab:row.rs", "Move to the other half");
    window.click("tab:palette.rs");
    let rows = ["palette.rs", "row.rs", "demo"];
    assert_eq!(
        window.tab_rows(&rows),
        [vec!["palette.rs"], vec!["demo", "row.rs"]]
    );
    assert!(!window.shows("log-demo"));

    fail_after(&mut app, &mut window, |window| window.type_text("x"));
    assert!(window.shows("log-demo"));
    assert_eq!(
        window.tab_rows(&rows),
        [vec!["palette.rs"], vec!["demo", "row.rs"]]
    );
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn a_failed_run_opens_its_log_in_the_window_it_was_started_from(cx: &mut TestAppContext) {
    let (mut app, mut started) = running(cx);
    let mut other = app.open(TARKKA);
    other.activate();
    fail(&mut started);
    assert!(started.shows("tab:demo"));
    pick(&mut other, FAILING);
    assert!(other.shows("run-failed"));
    assert!(!other.shows("tab:demo"));
}

#[gpui::test]
fn a_run_that_fails_while_another_project_shows_opens_no_log(cx: &mut TestAppContext) {
    let (mut app, mut window) = running(cx);
    pick(&mut window, FAILING);
    app.before_git_answers(|| {
        window.click("run");
        window.pick_in_palette("harbor");
    });
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("project:harbor"));
    assert!(!window.shows("tab:demo"));

    window.pick_in_palette("tarkka");
    pick(&mut window, FAILING);
    assert!(window.shows("run-failed"), "it didn't fail");
    assert!(!window.shows("tab:demo"));
}
