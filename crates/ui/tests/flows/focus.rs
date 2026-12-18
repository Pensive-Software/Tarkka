use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window};

/// A click on the title bar, with whatever closes what it opened.
type Click = fn(&mut Window);

/// Clicks the title bar's empty middle, which drags the window.
fn click_empty_title_bar(window: &mut Window) {
    window.click_inside("drag-right", 8., 8.);
}

/// The title bar's clicks that close what they open, then Run, which leaves a run going.
fn title_bar_clicks() -> [(&'static str, Click); 4] {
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
fn a_click_on_the_title_bar_leaves_the_focus_in_the_landing_palette(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_landing();
    window.activate();
    click_empty_title_bar(&mut window);
    assert!(window.focus_is_in(Area::Palette));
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
