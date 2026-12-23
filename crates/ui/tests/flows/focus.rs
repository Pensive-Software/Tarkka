use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window};

/// A click or keys that open something, with whatever closes it again.
type Visit = fn(&mut Window);

/// Clicks the title bar's empty middle, which drags the window.
fn click_empty_title_bar(window: &mut Window) {
    window.click_inside("drag-right", 8., 8.);
}

/// The title bar's clicks that close what they open, then Run, which leaves a run going.
fn title_bar_clicks() -> [(&'static str, Visit); 4] {
    [
        ("the Run picker closed by Escape", |window| {
            window.click("run-pick");
            window.press(Key::Dismiss);
        }),
        ("the Run picker closed by a click", |window| {
            window.click("run-pick");
            window.click("run-pick");
        }),
        ("the empty title bar", click_empty_title_bar),
        // Last, since a run going hides the picker.
        ("Run", |window| window.click("run")),
    ]
}

/// A window on the tarkka sample, the one the user is looking at, with the sample shell.
fn tarkka(cx: &mut TestAppContext) -> Window {
    let mut window = App::new(cx).with_shell().open(TARKKA);
    window.activate();
    window
}

#[gpui::test]
fn the_projects_keys_work_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = tarkka(cx);
    for (clicked, click) in title_bar_clicks() {
        window.click("rail:Changes");
        click(&mut window);
        window.press(Key::FilterFiles);
        assert!(
            window.shows("rail-selected:Files"),
            "Filter files did nothing after a click on {clicked}"
        );
    }
}

#[gpui::test]
fn a_click_on_the_title_bar_leaves_the_focus_in_the_terminal(cx: &mut TestAppContext) {
    let mut window = tarkka(cx);
    window.click("terminal");
    for (clicked, click) in title_bar_clicks() {
        click(&mut window);
        assert!(
            window.focus_is_in(Area::Terminal),
            "a click on {clicked} took the focus"
        );
    }
}

#[gpui::test]
fn a_click_on_empty_landing_space_leaves_the_focus_in_the_palette(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_landing();
    window.activate();
    window.click_at_pixels(16., 400.);
    assert!(window.focus_is_in(Area::Palette));
}

/// The palette, and a title bar menu, each closed by the keyboard and by a click.
fn palette_and_menus() -> [(&'static str, Visit); 4] {
    [
        ("the palette closed by Escape", |window| {
            window.press(Key::OpenPalette);
            window.press(Key::Dismiss);
        }),
        ("the palette closed by a click beside it", |window| {
            window.press(Key::OpenPalette);
            window.click_at_pixels(16., 400.);
        }),
        ("the Branch menu closed by Escape", |window| {
            window.click("branch");
            window.press(Key::Dismiss);
        }),
        ("the Branch menu closed by a click on its crumb", |window| {
            window.click("branch");
            window.click("branch");
        }),
    ]
}

#[gpui::test]
fn the_palette_and_a_title_bar_menu_give_the_focus_back_when_they_close(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    window.click("content");
    for (closed, visit) in palette_and_menus() {
        visit(&mut window);
        assert!(
            window.focus_is_in(Area::Editor),
            "{closed} left the focus outside the editor"
        );
    }
}

#[gpui::test]
fn escape_closes_settings_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = tarkka(cx);
    window.press(Key::OpenSettings);
    click_empty_title_bar(&mut window);
    window.press(Key::Dismiss);
    assert!(!window.shows("settings-page"));
    assert!(window.focus_is_in(Area::Project));
}

#[gpui::test]
fn a_click_on_a_tab_focuses_what_it_shows(cx: &mut TestAppContext) {
    let mut window = App::new(cx).with_shell().open_editor(TARKKA, "palette.rs");
    window.click("terminal");
    window.click("tab:palette.rs");
    assert!(window.focus_is_in(Area::Editor), "the file's tab");
    window.click("tab:zsh");
    assert!(window.focus_is_in(Area::Terminal), "the terminal's tab");
}

#[gpui::test]
fn closing_a_focused_terminal_s_tab_focuses_what_shows_next(cx: &mut TestAppContext) {
    let mut window = App::new(cx).with_shell().open_editor(TARKKA, "palette.rs");
    let closes: [(&str, Visit); 2] = [
        ("in its menu", |window| {
            window.pick_in_menu("tab:zsh", "Close")
        }),
        ("by its x", |window| window.click("close-tab:zsh")),
    ];
    for (closed, close) in closes {
        window.click("terminal");
        close(&mut window);
        assert!(
            window.focus_is_in(Area::Editor),
            "closing it {closed} left the focus outside the editor"
        );
    }
}

#[gpui::test]
fn a_click_on_go_to_line_in_the_palette_focuses_the_editor(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    window.press(Key::GoToLine);
    window.type_text("3");
    window.click("palette-row:Go to line 3");
    assert!(window.focus_is_in(Area::Editor));
}

/// Opens Settings and closes it again.
fn settings_visits() -> [(&'static str, Visit); 2] {
    [
        ("Ctrl comma then Escape", |window| {
            window.press(Key::OpenSettings);
            window.press(Key::Dismiss);
        }),
        ("the gear twice", |window| {
            window.click("settings");
            window.click("settings");
        }),
    ]
}

#[gpui::test]
fn settings_gives_the_focus_back_when_it_closes(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    for (visit, settings) in settings_visits() {
        window.click("content");
        settings(&mut window);
        assert!(
            window.focus_is_in(Area::Editor),
            "Settings by {visit} left the focus outside the editor"
        );
    }
}

#[gpui::test]
fn settings_from_the_palette_gives_the_focus_back_to_what_had_it_before_the_palette(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    window.click("content");
    window.press(Key::OpenPalette);
    window.type_text("settings");
    window.click("palette-row:Settings");
    window.press(Key::Dismiss);
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn the_trust_dialog_gives_the_focus_back_when_it_s_answered(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("terminal");
    app.trust_none();
    assert!(window.focus_is_in(Area::TrustDialog));
    window.press(Key::Dismiss);
    assert!(
        window.focus_is_in(Area::Terminal),
        "the dialog that asked on its own"
    );

    window.click("tab:palette.rs");
    window.press(Key::OpenSettings);
    window.click("rail:Run");
    window.click("trust-project");
    window.press(Key::Dismiss);
    assert!(
        window.focus_is_in(Area::Editor),
        "the dialog Settings' Run page opened"
    );

    // Trusting waits for Git to keep a trust key, so the dialog goes after the answer.
    window.click("restricted");
    window.click("trust-repository");
    assert!(!window.shows("trust-repository"));
    assert!(
        window.focus_is_in(Area::Editor),
        "the dialog answered Trust"
    );
}

#[gpui::test]
fn settings_closes_to_the_project_when_what_had_the_focus_is_no_longer_shown(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    window.click("content");
    window.press(Key::OpenSettings);
    // Stashing every change closes every open file's tab, so the editor shows nothing.
    window.pick_in_palette("Stash changes");
    window.press(Key::Dismiss);
    assert!(!window.shows("editor:palette.rs"), "the editor still shows");
    assert!(window.focus_is_in(Area::Project));
}
