use std::{collections::HashSet, mem};

use crate::test_support::px;
use gpui::{TestAppContext, VisualTestContext, size};
use model::fixtures;

use super::*;

/// The palette alone in a window, on the sample projects, with its input focused.
fn palette_window(cx: &mut TestAppContext) -> (Entity<PaletteView>, &mut VisualTestContext) {
    crate::test_support::init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    let (view, cx) = cx.add_window_view(|_, cx| PaletteView::new(projects, cx));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn a_setting_changes_where_the_windows_project_takes_it_from(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    let project = fixtures::TARKKA;
    cx.update(|_, cx| {
        Settings::load_project(project.0, "density = \"dense\"\n", cx);
    });
    view.update(cx, |view, cx| {
        view.shown = Some((project, PathBuf::from(fixtures::TARKKA_ROOT)));
        view.step_setting("density", 1, cx);
        view.step_setting("palette.show_tabs", 1, cx);
    });
    cx.update(|_, cx| {
        let settings = cx.global::<Settings>();
        // Calm is the user's value too, so the project no longer sets it.
        assert_eq!(settings.project_source(project.0), Some(""));
        assert!(
            settings.source().contains("show_tabs"),
            "{}",
            settings.source()
        );
        assert!(
            !settings.source().contains("density"),
            "{}",
            settings.source()
        );
    });
}

#[gpui::test]
fn a_stepper_moves_from_the_value_the_windows_project_shows(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    let project = fixtures::TARKKA;
    cx.update(|_, cx| {
        Settings::load_project(project.0, "density = \"dense\"\n", cx);
    });
    let dense = theme::DensityPreset::Dense.density().code.size.0 as u32;
    view.update(cx, |view, cx| {
        view.shown = Some((project, PathBuf::from(fixtures::TARKKA_ROOT)));
        view.step_setting("code_size", 1, cx);
    });
    cx.update(|_, cx| {
        let state = find_setting("code_size", cx)
            .unwrap()
            .state(Scope::Project(project.0), cx);
        let ControlState::Stepper { label, .. } = state else {
            panic!("code size shows {state:?}");
        };
        assert_eq!(label, format!("{} px", dense + 1));
    });
}

#[gpui::test]
fn arrow_keys_move_the_selection_and_wrap(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    let selected = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.selected);
    cx.simulate_keystrokes("down down up");
    assert_eq!(selected(cx), 1);
    cx.simulate_keystrokes("up up");
    let count = view.update(cx, |view, cx| view.results(cx).into_items().count());
    assert_eq!(selected(cx), count - 1);
}

#[gpui::test]
fn arrow_keys_scroll_the_selection_into_view(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    // Short enough that the results overflow.
    cx.simulate_resize(size(px(800.), px(300.)));
    cx.run_until_parked();
    let scroll = view.read_with(cx, |view, _| view.scroll.handle().clone());
    assert!(scroll.max_offset().y > Pixels::ZERO, "the results overflow");
    cx.simulate_keystrokes("up");
    // Rows keep their unscrolled bounds, so add the offset to see where one shows.
    let last = scroll.bounds_for_item(scroll.children_count() - 1).unwrap();
    assert!(scroll.offset().y < Pixels::ZERO);
    assert!(
        last.bottom() + scroll.offset().y <= scroll.bounds().bottom(),
        "the last row shows"
    );
    cx.simulate_keystrokes("down");
    // The first section's heading comes before its first row.
    let first = scroll.bounds_for_item(1).unwrap();
    assert!(
        first.top() + scroll.offset().y >= scroll.bounds().top(),
        "the first row shows"
    );
}

#[gpui::test]
fn tab_and_shift_tab_cycle_the_tabs(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    let tab = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.tab);
    let first = tab(cx);
    cx.simulate_keystrokes("tab");
    assert_ne!(tab(cx), first);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(tab(cx), first);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(tab(cx), *Tab::ALL.last().unwrap());
}

#[gpui::test]
fn right_applies_the_selected_rows_keyword(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    view.update(cx, |view, cx| {
        view.set_keyword(Some(Keyword::Project(None)), cx)
    });
    cx.simulate_keystrokes("right");
    let keyword = view.read_with(cx, |view, _| view.keyword.clone());
    assert!(
        matches!(keyword, Some(Keyword::Project(Some(_)))),
        "{keyword:?}"
    );
}

#[gpui::test]
fn left_steps_the_selected_settings_choice(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    view.update(cx, |view, cx| {
        view.set_keyword(Some(Keyword::Setting), cx);
        view.selected = view
            .results(cx)
            .into_items()
            .position(|item| item.action == Action::Step(OPEN_ON.key))
            .expect("the settings list has Open on");
    });
    let before = cx.update(|window, cx| OPEN_ON.get(window, cx));
    cx.simulate_keystrokes("left");
    assert_ne!(cx.update(|window, cx| OPEN_ON.get(window, cx)), before);
}

#[gpui::test]
fn backspace_in_an_empty_query_removes_the_keyword(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    view.update(cx, |view, cx| view.set_keyword(Some(Keyword::Branch), cx));
    cx.simulate_keystrokes("backspace");
    assert_eq!(view.read_with(cx, |view, _| view.keyword.clone()), None);
}

#[gpui::test]
fn an_all_caps_query_finds_what_the_lowercase_one_does_in_the_same_order(cx: &mut TestAppContext) {
    let (view, cx) = palette_window(cx);
    let mut found = |query: &str| {
        view.update(cx, |view, cx| {
            view.reset(None, None, Tab::All, false, cx);
            view.set_query(query, cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            let items = view.results(cx).into_items();
            items.map(|item| item.action).collect::<Vec<_>>()
        })
    };
    let theme = found("theme");
    assert!(theme.contains(&Action::Step("theme")), "{theme:?}");
    for query in ["theme", "setting:s", "active:f", "project:a", ">o"] {
        let lowercase = found(query);
        assert!(lowercase.len() > 1, "{query} finds {lowercase:?}");
        assert_eq!(found(&query.to_uppercase()), lowercase, "{query}");
    }
}

#[test]
fn a_typed_keyword_becomes_a_chip_and_keeps_the_rest() {
    assert_eq!(
        Typed::parse("project: multi"),
        Some((Typed::Keyword(Keyword::Project(None)), "multi"))
    );
    assert_eq!(
        Typed::parse(">fetch"),
        Some((Typed::Tab(Tab::Commands), "fetch"))
    );
    assert_eq!(Typed::parse("active:"), Some((Typed::Tab(Tab::Active), "")));
    assert_eq!(
        Typed::parse("setting:scrim"),
        Some((Typed::Keyword(Keyword::Setting), "scrim"))
    );
    assert_eq!(
        Typed::parse("stash: row"),
        Some((Typed::Keyword(Keyword::Stash), "row"))
    );
    assert_eq!(
        Typed::parse(":128"),
        Some((Typed::Keyword(Keyword::Line), "128"))
    );
    assert_eq!(Typed::parse("projects"), None);
}

#[test]
fn every_keyword_parses_from_its_own_prefix() {
    let variants: HashSet<_> = Keyword::TYPED.iter().map(mem::discriminant).collect();
    assert_eq!(
        variants.len(),
        Keyword::TYPED.len(),
        "a keyword is listed twice"
    );
    for keyword in Keyword::TYPED {
        let prefix = keyword.prefix();
        assert_eq!(
            Typed::parse(prefix),
            Some((Typed::Keyword(keyword), "")),
            "{prefix}"
        );
    }
}
