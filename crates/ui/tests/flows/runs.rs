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

/// Picks the configuration named `name` in the Run button's picker.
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
fn the_run_button_shows_a_stopped_run_as_soon_as_it_ends(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-restart"), "not drawn running");

    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(!window.shows("run-restart"), "still drawn running");
    assert!(!window.shows("run-failed"), "a stop drawn as a failure");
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

#[gpui::test]
fn escape_closes_the_run_picker(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    window.click("run-pick");
    assert!(window.focus_is_in(Area::Menu));
    window.press(Key::Dismiss);
    assert!(!window.shows("run-edit"));
    assert!(window.focus_is_in(Area::Project));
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
