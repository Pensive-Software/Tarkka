#![expect(
    clippy::disallowed_methods,
    reason = "tests click and scroll at window pixels"
)]

use std::sync::Arc;

use components::RunAction;
use gpui::{TestAppContext, VisualTestContext, px};
use model::fixtures::{self, HARBOR, TARKKA};

use super::*;
use crate::{
    popover::PopoverHost,
    test_support::{click, run_frames, tarkka_window},
};

fn palette_open(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |tarkka, _| tarkka.palette_open())
}

fn input_focused(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| view.read(cx).palette.focus_handle(cx).is_focused(window))
}

#[gpui::test]
fn a_window_reads_the_project_it_switches_to_before_drawing_it(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    cx.update(|_, cx| {
        settings::Settings::load_project(HARBOR.0, "palette.open_on = \"commands\"\n", cx);
    });
    let tab = view.update_in(cx, |tarkka, window, cx| {
        tarkka.show_project(HARBOR, window, cx);
        tarkka.open_palette(None, window, cx);
        tarkka.palette.read(cx).tab()
    });
    assert_eq!(tab, Tab::Commands);
}

#[gpui::test]
fn escape_closes_the_palette_wherever_focus_is(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(OpenPalette);
    view.update_in(cx, |tarkka, window, cx| {
        window.focus(&tarkka.focus_handle, cx)
    });
    assert!(!input_focused(&view, cx));

    cx.simulate_keystrokes("escape");
    assert!(!palette_open(&view, cx));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn leaving_a_mock_puts_back_the_settings_it_changed(cx: &mut TestAppContext) {
    use settings::Settings;

    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    let source =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Settings>().source().into());
    let before: String = source(cx);
    cx.dispatch_action(ViewMocks);
    for mock in crate::mocks() {
        let id = mock.id();
        view.update_in(cx, |tarkka, window, cx| {
            tarkka.open_mock(mock, false, window, cx)
        });
        cx.run_until_parked();
        cx.dispatch_action(ViewMocks);
        assert_eq!(source(cx), before, "{id} left its settings behind");
    }
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn opening_settings_over_a_component_mock_leaves_the_mocks(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(ViewMocks);
    let tooltips = components::mocks()
        .into_iter()
        .find(|mock| mock.id() == "tooltip/gallery")
        .unwrap();
    view.update_in(cx, |tarkka, window, cx| {
        tarkka.open_mock(tooltips, true, window, cx)
    });
    cx.run_until_parked();

    cx.dispatch_action(OpenSettings);
    view.read_with(cx, |tarkka, _| {
        assert!(tarkka.mocks.is_none());
        assert!(tarkka.settings.is_some());
    });
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn the_mock_browser_closes_the_palette(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(OpenPalette);
    cx.dispatch_action(ViewMocks);
    assert!(!palette_open(&view, cx));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn a_demo_starts_on_the_mock_it_names(cx: &mut TestAppContext) {
    use gpui::size;

    cx.update(|cx| {
        theme::init(cx);
        crate::init(cx);
    });
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    // GPUI's test windows can't maximize, so the demo opens windowed.
    let size = Some(size(px(960.), px(640.)));
    let opened = cx
        .update(|cx| crate::open_demo_window(projects.clone(), Some("project/unsaved"), size, cx));
    assert_eq!(opened, Ok(()));
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()[0]);
    let shown = window
        .update(cx, |root, _, cx| {
            let tarkka = root.downcast::<Tarkka>().unwrap();
            tarkka.read(cx).mocks.as_ref().and_then(MockMode::shown_id)
        })
        .unwrap();
    assert_eq!(shown.as_deref(), Some("project/unsaved"));

    let missing = cx.update(|cx| crate::open_demo_window(projects, Some("project/nope"), size, cx));
    assert!(missing.unwrap_err().contains("`project/nope`"));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn the_mock_browser_opens_a_mock_and_puts_the_app_back(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    let mocks = |cx: &mut VisualTestContext| {
        view.read_with(cx, |tarkka, _| {
            tarkka.mocks.as_ref().map(|mode| mode.shown.is_some())
        })
    };
    let row_height = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.density().row_height);
    let calm = row_height(cx);

    cx.dispatch_action(ViewMocks);
    assert_eq!(mocks(cx), Some(false));

    let browser = view.read_with(cx, |tarkka, _| tarkka.mock_browser().unwrap());
    // A Dense mock changes the density for the whole app.
    browser.update(cx, |browser, cx| {
        browser.set_filter("project/some_staged_dense", cx)
    });
    cx.simulate_keystrokes("enter");
    assert_eq!(mocks(cx), Some(true));
    assert_ne!(row_height(cx), calm);

    cx.dispatch_action(ViewMocks);
    assert_eq!(mocks(cx), Some(false));
    assert_eq!(row_height(cx), calm);

    cx.simulate_keystrokes("escape");
    assert_eq!(mocks(cx), None);
    let project_focused = cx.update(|window, cx| {
        let project = view.read(cx).project_view().unwrap();
        project.focus_handle(cx).is_focused(window)
    });
    assert!(project_focused);
}

fn menu_open<K: 'static, V: PopoverHost<K>>(view: &Entity<V>, cx: &mut VisualTestContext) -> bool {
    view.update(cx, |view, _| view.popover().key().is_some())
}

/// A window on the tarkka sample that reports focus changes, as one the user is looking at.
fn active_window(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
    let (view, cx) = tarkka_window(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn escape_closes_a_settings_menu_in_the_palette_before_the_palette(cx: &mut TestAppContext) {
    let (view, cx) = active_window(cx);
    cx.dispatch_action(OpenPalette);
    cx.simulate_input("theme");
    let palette = view.read_with(cx, |tarkka, _| tarkka.palette.clone());
    palette.update_in(cx, |palette, window, cx| {
        palette.open_popover("theme", window, cx)
    });
    cx.run_until_parked();
    assert!(menu_open(&palette, cx));

    cx.simulate_keystrokes("escape");
    assert!(!menu_open(&palette, cx));
    assert!(
        palette_open(&view, cx),
        "Escape closed the palette with the menu"
    );
    assert!(input_focused(&view, cx));
    cx.simulate_keystrokes("escape");
    assert!(!palette_open(&view, cx));
}

#[gpui::test]
fn escape_closes_a_settings_menu_before_settings(cx: &mut TestAppContext) {
    let (view, cx) = active_window(cx);
    cx.dispatch_action(OpenSettings);
    let settings = view.read_with(cx, |tarkka, _| {
        tarkka.settings.as_ref().unwrap().view.clone()
    });
    settings.update_in(cx, |settings, window, cx| {
        settings.open_popover("theme", window, cx)
    });
    cx.run_until_parked();
    assert!(menu_open(&settings, cx));

    cx.simulate_keystrokes("escape");
    assert!(!menu_open(&settings, cx));
    let settings_open =
        |cx: &mut VisualTestContext| view.read_with(cx, |tarkka, _| tarkka.settings.is_some());
    assert!(settings_open(cx), "Escape closed Settings with the menu");
    cx.simulate_keystrokes("escape");
    assert!(!settings_open(cx));
}

#[gpui::test]
fn escape_closes_the_run_picker_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let (view, cx) = active_window(cx);
    let before = cx.update(|window, cx| window.focused(cx)).unwrap();
    view.update_in(cx, |tarkka, window, cx| {
        tarkka.open_popover(ButtonMenu::Run, window, cx)
    });
    cx.run_until_parked();
    assert!(menu_open(&view, cx));

    cx.simulate_keystrokes("escape");
    assert!(!menu_open(&view, cx));
    cx.update(|window, _| assert!(before.is_focused(window)));
}

/// An active window on the tarkka sample, with the sample shell shown and focused in a terminal.
fn terminal_window(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
    cx.update(|cx| {
        let terminals =
            cx.new(|_| model::Terminals::new(Some(Arc::new(fixtures::FakePty::default()))));
        model::Terminals::set_global(terminals, cx);
    });
    let (view, cx) = active_window(cx);
    let project = view.read_with(cx, |tarkka, _| tarkka.project_view().unwrap());
    project.update_in(cx, |project, window, cx| {
        project.show_last_terminal(window, cx)
    });
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn a_focused_terminal_gets_ctrl_g_unless_tarkka_comes_first(cx: &mut TestAppContext) {
    use crate::terminal::options::{CTRL_KEYS, CtrlKeys};

    let (view, cx) = terminal_window(cx);
    let echoed = |cx: &mut VisualTestContext| {
        let project = view.read_with(cx, |tarkka, _| tarkka.project_view().unwrap());
        let terminal = project.read_with(cx, |project, cx| project.shown_terminal(cx).unwrap());
        let screen = terminal.read_with(cx, |terminal, _| terminal.screen().contents());
        screen.matches("^G").count()
    };
    cx.simulate_keystrokes("ctrl-g");
    cx.run_until_parked();
    assert!(
        !palette_open(&view, cx),
        "Go to line opened instead of the shell getting it"
    );
    assert_eq!(echoed(cx), 1, "the shell didn't get Ctrl G once");

    cx.update(|_, cx| CTRL_KEYS.set(CtrlKeys::Tarkka, cx));
    cx.simulate_keystrokes("ctrl-g");
    cx.run_until_parked();
    assert!(palette_open(&view, cx), "Go to line didn't open");
    assert_eq!(echoed(cx), 1, "the shell got Ctrl G too");
}

/// A window on the tarkka sample whose runs go to the sample shell.
fn running_window(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
    cx.update(|cx| {
        let runs = cx.new(|_| model::Runs::new(Some(Arc::new(fixtures::FakePty::default()))));
        model::Runs::set_global(runs, cx);
    });
    active_window(cx)
}

fn run_status(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> Option<model::RunStatus> {
    view.read_with(cx, |tarkka, cx| Some(tarkka.shown_run(cx)?.0))
}

fn press_run(view: &Entity<Tarkka>, action: RunAction, cx: &mut VisualTestContext) {
    view.update_in(cx, |tarkka, window, cx| {
        tarkka.run_action(action, window, cx)
    });
    cx.run_until_parked();
}

#[gpui::test]
fn run_starts_the_chosen_configuration_and_stop_stops_it(cx: &mut TestAppContext) {
    let (view, cx) = running_window(cx);
    assert_eq!(run_status(&view, cx), None);
    let run = cx.debug_bounds("run").unwrap();
    click(cx, run.center());
    cx.run_until_parked();
    assert!(matches!(
        run_status(&view, cx),
        Some(model::RunStatus::Running { .. })
    ));

    let stop = cx.debug_bounds("run").unwrap();
    click(cx, stop.center());
    cx.run_until_parked();
    assert_eq!(run_status(&view, cx), Some(model::RunStatus::Ended));
}

#[gpui::test]
fn a_run_that_fails_shows_on_the_run_button(cx: &mut TestAppContext) {
    let (view, cx) = running_window(cx);
    press_run(&view, RunAction::Choose(1), cx);
    press_run(&view, RunAction::Run, cx);
    assert_eq!(run_status(&view, cx), Some(model::RunStatus::Failed));
    view.read_with(cx, |tarkka, _| {
        assert!(tarkka.run_notice.on(RunControl).is_none())
    });
}

#[gpui::test]
fn without_a_shell_run_says_it_needs_the_desktop_app(cx: &mut TestAppContext) {
    let (view, cx) = active_window(cx);
    press_run(&view, RunAction::Run, cx);
    assert_eq!(run_status(&view, cx), None);
    view.read_with(cx, |tarkka, _| {
        assert!(tarkka.run_notice.on(RunControl).is_some())
    });
}

#[gpui::test]
fn edit_in_the_run_picker_opens_settings_on_run(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    press_run(&view, RunAction::EditConfigs, cx);
    run_frames(cx, Duration::from_millis(480));
    assert!(view.read_with(cx, |tarkka, _| tarkka.settings_view().is_some()));
    assert!(cx.debug_bounds("local-runs").is_some());
}

#[gpui::test]
fn a_picked_configuration_stays_picked_as_others_come_and_go(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    let local = |names: &[&str], cx: &mut VisualTestContext| {
        let text: String = names
            .iter()
            .map(|name| format!("[[run]]\nname = \"{name}\"\ncommand = \"echo {name}\"\n"))
            .collect();
        cx.update(|_, cx| settings::Settings::load_project(TARKKA.0, &text, cx));
        cx.run_until_parked();
    };
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |tarkka, cx| Some(tarkka.shown_config(cx)?.1.name))
    };
    local(&["trace", "docs", "bench"], cx);
    let projects = view.read_with(cx, |tarkka, cx| {
        tarkka.projects.read(cx).run_configs(TARKKA).len()
    });
    press_run(&view, RunAction::Choose(projects + 1), cx);
    assert_eq!(shown(cx).as_deref(), Some("docs"));

    local(&["docs", "bench"], cx);
    assert_eq!(shown(cx).as_deref(), Some("docs"), "one above it removed");
    local(&["first", "docs", "bench"], cx);
    assert_eq!(shown(cx).as_deref(), Some("docs"), "one added above it");
    local(&["bench"], cx);
    assert_eq!(shown(cx).as_deref(), Some("tarkka"), "gone, so the first");
}

/// Draws a few frames, well within the second the Run button's clock waits.
fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    run_frames(cx, Duration::from_millis(50));
}

#[gpui::test]
fn the_run_button_shows_a_failure_as_soon_as_the_run_ends(cx: &mut TestAppContext) {
    let (view, cx) = running_window(cx);
    press_run(&view, RunAction::Choose(1), cx);
    let run = cx.debug_bounds("run").unwrap();
    click(cx, run.center());
    draw(cx);
    assert!(cx.debug_bounds("run-failed").is_some(), "not drawn failed");
    assert!(
        cx.debug_bounds("run-restart").is_none(),
        "still drawn running"
    );
}

#[gpui::test]
fn the_run_button_shows_a_stopped_run_as_soon_as_it_ends(cx: &mut TestAppContext) {
    let (_, cx) = running_window(cx);
    let run = cx.debug_bounds("run").unwrap();
    click(cx, run.center());
    draw(cx);
    assert!(
        cx.debug_bounds("run-restart").is_some(),
        "not drawn running"
    );

    let stop = cx.debug_bounds("run").unwrap();
    click(cx, stop.center());
    draw(cx);
    assert!(
        cx.debug_bounds("run-restart").is_none(),
        "still drawn running"
    );
    assert!(
        cx.debug_bounds("run-failed").is_none(),
        "a stop drawn as a failure"
    );
}

#[gpui::test]
fn the_log_segment_opens_the_runs_log(cx: &mut TestAppContext) {
    let (view, cx) = running_window(cx);
    press_run(&view, RunAction::Run, cx);
    draw(cx);
    assert!(cx.debug_bounds("log-tarkka").is_none());
    let log = cx.debug_bounds("run-log").expect("no log segment");
    click(cx, log.center());
    draw(cx);
    assert!(
        cx.debug_bounds("log-tarkka").is_some(),
        "the log isn't drawn"
    );
}
