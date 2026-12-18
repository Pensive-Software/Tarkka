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
fn the_palette_and_the_title_bar_menus_give_the_focus_back_when_they_close(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open_changes(TARKKA);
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
