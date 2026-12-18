use gpui::TestAppContext;
use model::fixtures::{TARKKA, TARKKA_ROOT};

use crate::driver::{App, Area, Key};

#[gpui::test]
fn a_focused_terminal_gets_ctrl_g_unless_tarkka_comes_first(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("terminal");
    assert!(window.focus_is_in(Area::Terminal));
    let echoed = |app: &App| app.terminal_screen(TARKKA_ROOT).matches("^G").count();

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
