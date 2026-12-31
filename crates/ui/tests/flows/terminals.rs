use std::time::Duration;

use gpui::TestAppContext;
use model::{
    UNDO_FOR,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window};

/// The tarkka sample's Changes panel, where terminals run the sample shell.
fn with_terminals(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx).with_shell();
    let window = app.open_changes(TARKKA);
    (app, window)
}

/// How many terminals the Terminal button's menu lists, and which it marks shown, counting from
/// 0 with the one used last first.
fn terminals(window: &mut Window) -> (usize, Option<usize>) {
    window.click("terminal-pick");
    let listed = window.count("terminal-row:");
    let shown = (0..listed).find(|index| window.shows(&format!("terminal-shown:{index}")));
    window.press(Key::Dismiss);
    (listed, shown)
}

fn new_terminal(window: &mut Window) {
    window.click("terminal-pick");
    window.click("menu-item:New terminal");
}

/// Shows the terminal at `index` in the menu's list.
fn choose(window: &mut Window, index: usize) {
    window.click("terminal-pick");
    window.click(&format!("terminal-row:{index}"));
}

fn show_a_file(window: &mut Window) {
    window.click("row:row.rs");
}

/// Whether typing `later` lands in the terminal `earlier` was typed into.
fn types_into_the_same_terminal(
    app: &App,
    window: &mut Window,
    earlier: &str,
    later: &str,
) -> bool {
    window.type_text(later);
    (app.terminal_screens(TARKKA_ROOT).iter())
        .any(|screen| screen.contains(earlier) && screen.contains(later))
}

/// One terminal tab is open, its label not repeated.
fn one_terminal_tab(window: &mut Window) -> bool {
    window.shows("tab:zsh") && !window.shows("tab:zsh 2")
}

#[gpui::test]
fn a_focused_terminal_gets_ctrl_g_unless_tarkka_comes_first(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("terminal");
    assert!(window.focus_is_in(Area::Terminal));
    let echoed = |app: &App| {
        app.terminal_screens(TARKKA_ROOT)
            .concat()
            .matches("^G")
            .count()
    };

    window.press(Key::GoToLine);
    assert!(
        !window.shows("palette"),
        "Go to line opened instead of the shell getting it"
    );
    assert_eq!(echoed(&app), 1, "the shell didn't get Ctrl G once");

    app.user_settings("terminal.ctrl_keys = \"tarkka\"\n");
    window.press(Key::GoToLine);
    assert!(window.shows("palette"), "Go to line didn't open");
    assert_eq!(echoed(&app), 1, "the shell got Ctrl G too");
}

/// The button starts a terminal, and after a file it shows that terminal again under `tabs`, the
/// user's setting for tabs.
fn the_terminal_shows_again_after_a_file(tabs: &str, cx: &mut TestAppContext) {
    let (mut app, mut window) = with_terminals(cx);
    app.user_settings(&format!("editor.tabs = \"{tabs}\"\n"));
    window.click("terminal");
    assert_eq!(terminals(&mut window), (1, Some(0)));
    show_a_file(&mut window);
    assert_eq!(terminals(&mut window), (1, None));

    window.click("terminal");
    assert_eq!(terminals(&mut window), (1, Some(0)), "it started another");
    app.user_settings("editor.tabs = \"per_file\"\n");
    assert!(one_terminal_tab(&mut window), "it took a new tab");
}

#[gpui::test]
fn with_tabs_the_button_shows_the_same_terminal_after_a_file(cx: &mut TestAppContext) {
    the_terminal_shows_again_after_a_file("per_file", cx);
}

#[gpui::test]
fn with_tabs_off_the_button_shows_the_same_terminal_after_a_file(cx: &mut TestAppContext) {
    the_terminal_shows_again_after_a_file("off", cx);
}

#[gpui::test]
fn the_button_shows_the_terminal_used_last(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.activate();
    window.click("terminal");
    window.type_text("first");
    new_terminal(&mut window);
    // The new terminal is listed first now.
    choose(&mut window, 1);
    show_a_file(&mut window);
    window.click("terminal");
    assert!(types_into_the_same_terminal(
        &app,
        &mut window,
        "first",
        "again"
    ));
}

#[gpui::test]
fn clicking_into_a_terminal_makes_it_the_one_used_last(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.activate();
    window.click("terminal");
    window.type_text("first");
    new_terminal(&mut window);
    window.click("tab:zsh");
    window.click("content");
    assert!(window.focus_is_in(Area::Terminal));
    show_a_file(&mut window);
    window.click("terminal");
    assert!(types_into_the_same_terminal(
        &app,
        &mut window,
        "first",
        "again"
    ));
}

#[gpui::test]
fn closing_a_terminals_tab_ends_its_shell_once_the_undo_time_passes(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.click("terminal");
    window.click("close-tab:zsh");
    assert_eq!(terminals(&mut window), (0, None));
    assert_eq!(
        app.shells_running(),
        1,
        "it ended while Undo could bring it back"
    );

    window.wait(UNDO_FOR);
    assert_eq!(app.shells_running(), 0);
}

#[gpui::test]
fn a_closed_terminals_toast_runs_its_time_down_and_holds_it_under_the_pointer(
    cx: &mut TestAppContext,
) {
    let (_app, mut window) = with_terminals(cx);
    window.click("terminal");
    window.click("close-tab:zsh");
    let full = window.bounds("toast-timer").size.width;
    // How much of the time to bring it back the line shows left, after `passed` more of it.
    let left_after = |passed, window: &mut Window| {
        window.wait(passed);
        window.bounds("toast-timer").size.width / full
    };
    let near = |left: f32, expected: f32| assert!((left - expected).abs() < 0.01, "{left}");

    near(left_after(UNDO_FOR / 4, &mut window), 0.75);
    window.hover("toast");
    near(left_after(UNDO_FOR / 4, &mut window), 0.75);
    window.hover("terminal-pick");
    near(left_after(UNDO_FOR / 4, &mut window), 0.5);
}

/// The seconds that closed terminals' toasts say are left, the fewest first.
fn seconds_left(window: &mut Window) -> Vec<u64> {
    let says = |seconds: &u64| {
        let unit = if *seconds == 1 { "second" } else { "seconds" };
        window.shows(&format!("toast-note:Its shell stops in {seconds} {unit}"))
    };
    (0..=UNDO_FOR.as_secs()).filter(says).collect()
}

#[gpui::test]
fn a_closed_terminals_toast_counts_its_seconds_down_and_stops_under_the_pointer(
    cx: &mut TestAppContext,
) {
    let (_app, mut window) = with_terminals(cx);
    window.click("terminal");
    window.click("close-tab:zsh");
    let full = UNDO_FOR.as_secs();
    let moment = Duration::from_millis(100);
    assert_eq!(seconds_left(&mut window), [full]);
    window.wait(Duration::from_secs(1) - moment);
    assert_eq!(seconds_left(&mut window), [full], "it changed early");
    window.wait(moment * 2);
    assert_eq!(seconds_left(&mut window), [full - 1], "it changed late");

    window.hover("toast");
    window.wait(UNDO_FOR);
    assert_eq!(seconds_left(&mut window), [full - 1], "it ran while held");
    window.hover("terminal-pick");
    window.wait(Duration::from_secs(1));
    assert_eq!(seconds_left(&mut window), [full - 2]);

    window.wait(Duration::from_secs(full - 2) - moment * 2);
    assert_eq!(seconds_left(&mut window), [1], "just before it goes");
    window.wait(moment * 2);
    assert!(!window.shows("toast"));
}

#[gpui::test]
fn each_closed_terminals_toast_counts_its_own_seconds(cx: &mut TestAppContext) {
    let (_app, mut window) = with_terminals(cx);
    window.click("terminal");
    new_terminal(&mut window);
    window.click("close-tab:zsh 2");
    window.wait(Duration::from_secs(3));
    window.click("close-tab:zsh");
    let full = UNDO_FOR.as_secs();
    assert_eq!(seconds_left(&mut window), [full - 3, full]);
    window.wait(Duration::from_secs(1));
    assert_eq!(seconds_left(&mut window), [full - 4, full - 1]);
}

/// Closes a terminal's tab with tabs on, then brings it back with Undo under `tabs`.
fn undo_brings_back_a_closed_terminal(tabs: &str, cx: &mut TestAppContext) {
    let (mut app, mut window) = with_terminals(cx);
    window.click("terminal");
    window.click("close-tab:zsh");
    app.user_settings(&format!("editor.tabs = \"{tabs}\"\n"));

    window.click("toast-undo");
    assert_eq!(terminals(&mut window), (1, Some(0)));
    assert!(!window.shows("toast-undo"));
    window.wait(UNDO_FOR * 2);
    assert_eq!(app.shells_running(), 1, "the shell ended after all");
}

#[gpui::test]
fn with_tabs_undo_brings_back_a_closed_terminal(cx: &mut TestAppContext) {
    undo_brings_back_a_closed_terminal("per_file", cx);
}

#[gpui::test]
fn with_tabs_off_undo_brings_back_a_closed_terminal(cx: &mut TestAppContext) {
    undo_brings_back_a_closed_terminal("off", cx);
}

#[gpui::test]
fn the_x_on_a_closed_terminals_toast_ends_its_shell_now(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.click("terminal");
    window.click("close-tab:zsh");
    window.click("toast-close");
    assert_eq!(app.shells_running(), 0);
    assert!(!window.shows("toast-close"));
}

/// The menu offers End on each terminal but the one shown.
#[gpui::test]
fn ending_a_terminal_from_the_menu_closes_its_tab(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.click("terminal");
    new_terminal(&mut window);
    window.click("terminal-pick");
    window.click("icon-button:End");
    window.press(Key::Dismiss);
    assert_eq!(app.shells_running(), 1);
    assert_eq!(terminals(&mut window), (1, Some(0)));
    assert!(one_terminal_tab(&mut window), "its tab stayed");
}

#[gpui::test]
fn escape_goes_to_a_focused_terminal_and_not_to_an_open_search(cx: &mut TestAppContext) {
    let (app, mut window) = with_terminals(cx);
    window.press(Key::SearchCommits);
    window.click("terminal");
    assert!(window.focus_is_in(Area::Terminal));
    window.press(Key::Dismiss);
    assert!(window.shows("icon-button:Close search"));
    let screens = app.terminal_screens(TARKKA_ROOT).concat();
    assert_eq!(screens.matches("^[").count(), 1);
}
