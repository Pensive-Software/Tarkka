use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window};

/// A click on the title bar, with whatever closes what it opened.
type Click = fn(&mut Window);

/// Clicks the title bar's empty middle, which drags the window.
fn click_empty_title_bar(window: &mut Window) {
    window.click_inside("drag-right", 8., 8.);
}

#[gpui::test]
fn the_projects_keys_work_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = App::new(cx).with_shell().open(TARKKA);
    window.activate();
    let clicks: [(&str, Click); 4] = [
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
    ];
    for (clicked, click) in clicks {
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
fn escape_closes_settings_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.press(Key::OpenSettings);
    click_empty_title_bar(&mut window);
    window.press(Key::Dismiss);
    assert!(!window.shows("settings-page"));
    assert!(window.focus_is_in(Area::Project));
}
