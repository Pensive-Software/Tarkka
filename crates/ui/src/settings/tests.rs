use std::sync::Arc;

use crate::test_support::px;
use components::WHEEL_GLIDE;
use gpui::{Modifiers, ScrollDelta, TestAppContext, VisualTestContext, point};
use model::fixtures::{self, FakeConfig, TARKKA};

use super::*;
use crate::test_support::{self, init, run_frames};

fn settings_window(cx: &mut TestAppContext) -> (Entity<SettingsView>, &mut VisualTestContext) {
    init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    test_support::settings_window(projects, cx)
}

/// A category only a project lists, and one after it that every scope lists, so it sits at a
/// different place in each outline.
static PROJECT_ONLY: settings::Category =
    settings::Category::new("Project only", "Listed for a project");
static AFTER: settings::Category = settings::Category::new("After", "Listed everywhere");
static PROJECT_ONLY_SETTING: settings::Setting<bool> = settings::Setting {
    key: "test.project_only",
    name: "Project only",
    description: "",
    default: false,
    control: settings::Control::Toggle,
};
static AFTER_SETTING: settings::Setting<bool> = settings::Setting {
    key: "test.after",
    name: "After",
    description: "",
    default: false,
    control: settings::Control::Toggle,
};

fn declare_project_only(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let page = settings::Page::new(&PROJECT_ONLY, "Page");
        Settings::declare_per_project(
            page,
            [&PROJECT_ONLY_SETTING as &dyn settings::AnySetting],
            cx,
        );
        let page = settings::Page::new(&AFTER, "Page");
        Settings::declare(page, [&AFTER_SETTING as &dyn settings::AnySetting], cx);
    });
}

#[gpui::test]
fn leaving_a_category_only_projects_list_for_everywhere_goes_to_the_top(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    declare_project_only(cx);
    let project = Scope::Project(model::fixtures::TARKKA);
    let only = view.update(cx, |view, cx| {
        view.show_scope(project, cx);
        let outline = view.outline(cx);
        let only = outline
            .iter()
            .position(|it| it.name == PROJECT_ONLY.name())
            .unwrap();
        view.jump_to_place(Place::Category(&PROJECT_ONLY), cx);
        only
    });
    assert_eq!(current(&view, cx).category, only);
    view.update(cx, |view, cx| view.show_scope(Scope::Everywhere, cx));
    assert_eq!(current(&view, cx), Spot::START);
}

#[gpui::test]
fn switching_scope_stays_in_a_category_both_list(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    declare_project_only(cx);
    let project = Scope::Project(model::fixtures::TARKKA);
    let after = |scope, cx: &mut VisualTestContext| {
        let outline = cx.update(|_, cx| outline(scope, Some(TARKKA), cx));
        outline
            .iter()
            .position(|it| it.name == AFTER.name())
            .unwrap()
    };
    view.update(cx, |view, cx| {
        view.jump_to_place(Place::Category(&AFTER), cx)
    });
    view.update(cx, |view, cx| view.show_scope(project, cx));
    assert_eq!(current(&view, cx).category, after(project, cx));
    assert_ne!(after(project, cx), after(Scope::Everywhere, cx));
}

/// A category that shows a project's settings whichever way the view is switched, though its
/// setting can be set everywhere.
static FIXED: settings::Category =
    settings::Category::new("Fixed", "A project's, either way").project_only();
static FIXED_SETTING: settings::Setting<bool> = settings::Setting {
    key: "test.fixed",
    name: "Fixed",
    description: "",
    default: false,
    control: settings::Control::Toggle,
};

fn declare_fixed(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let page = settings::Page::new(&FIXED, "Page");
        Settings::declare(page, [&FIXED_SETTING as &dyn settings::AnySetting], cx);
    });
}

/// The fixed category's place in the view's outline, and the scope it shows.
fn fixed(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Option<(usize, Scope)> {
    view.read_with(cx, |view, cx| {
        view.outline(cx)
            .iter()
            .enumerate()
            .find(|(_, category)| category.name == FIXED.name())
            .map(|(index, category)| (index, category.scope))
    })
}

#[gpui::test]
fn a_project_only_category_shows_the_project_and_leaves_the_switch_alone(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    declare_fixed(cx);
    let (index, scope) = fixed(&view, cx).expect("listed while switched to Everywhere");
    assert_eq!(scope, Scope::Project(TARKKA));

    view.update_in(cx, |view, window, cx| view.show_category(index, window, cx));
    view.update_in(cx, |view, window, cx| view.show_category(0, window, cx));
    assert_eq!(view.read_with(cx, |view, _| view.scope), Scope::Everywhere);
}

#[gpui::test]
fn opening_a_project_only_setting_leaves_the_switch_alone(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    declare_fixed(cx);
    let place = Place::Setting {
        key: FIXED_SETTING.key,
        scope: Scope::Project(TARKKA),
    };
    view.update(cx, |view, cx| view.jump_to_place(place, cx));
    let (index, _) = fixed(&view, cx).unwrap();
    assert_eq!(current(&view, cx).category, index);
    assert_eq!(view.read_with(cx, |view, _| view.scope), Scope::Everywhere);
}

#[gpui::test]
fn a_project_only_category_isnt_listed_without_a_project(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    declare_fixed(cx);
    view.update(cx, |view, _| view.project = None);
    assert_eq!(fixed(&view, cx), None);
}

fn offset(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |view, _| view.scroll.handle().offset().y)
}

fn scroll(delta: ScrollDelta, cx: &mut VisualTestContext) {
    let position = cx.debug_bounds("settings-page").unwrap().center();
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.simulate_event(ScrollEvent {
        position,
        delta,
        ..Default::default()
    });
}

/// Lets every glide and fade finish a frame at a time, and draws the frames that follow.
fn settle(cx: &mut VisualTestContext) {
    run_frames(cx, Duration::from_millis(480));
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn current(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Spot {
    view.read_with(cx, |view, _| view.current)
}

#[gpui::test]
fn settings_toml_says_when_settings_are_only_in_memory(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    // As the demo and browser builds have it.
    cx.update(|_, cx| {
        let files = cx.new(|_| ConfigFiles::new(Arc::new(FakeConfig::default())));
        ConfigFiles::set_global(files, cx);
    });
    view.update(cx, |view, cx| view.use_tool(Tool::OpenFile, cx));
    cx.run_until_parked();
    let severity = view.read_with(cx, |view, _| {
        view.notice.on(Tool::OpenFile).map(|notice| notice.severity)
    });
    assert_eq!(severity, Some(model::Severity::Warning));
}

#[gpui::test]
fn clicking_any_page_scrolls_it_to_the_top_and_marks_its_first_setting(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    let pages: Vec<usize> = view.update(cx, |view, cx| {
        view.outline(cx)
            .iter()
            .map(|category| category.pages.len())
            .collect()
    });
    for (category, count) in pages.into_iter().enumerate() {
        view.update_in(cx, |view, window, cx| {
            view.show_category(category, window, cx)
        });
        settle(cx);
        for page in 0..count {
            let spot = Spot { category, page };
            view.update_in(cx, |view, window, cx| view.show_page(spot, window, cx));
            settle(cx);
            // Items keep their unscrolled bounds, so add the offset to see where one shows.
            let (top, shown) = view.read_with(cx, |view, _| {
                let scroll = view.scroll.handle();
                let index = view.anchors.iter().position(|a| *a == Anchor::Page(spot));
                let item = index.and_then(|index| scroll.bounds_for_item(index));
                let shown = item.map(|item| item.top() + scroll.offset().y);
                (scroll.bounds().top(), shown)
            });
            assert_eq!(shown, Some(top), "{spot:?}");
            let marked = view.read_with(cx, |view, _| (view.current, view.reading));
            assert_eq!(marked, (spot, 0));
        }
    }
}

#[gpui::test]
fn the_wheel_stops_at_the_end_of_a_category(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    let last = view.update(cx, |view, cx| view.outline(cx)[0].pages.len() - 1);
    scroll(ScrollDelta::Pixels(point(px(0.), px(-10_000.))), cx);
    settle(cx);
    assert_eq!(
        current(&view, cx),
        Spot {
            category: 0,
            page: last
        }
    );
}

#[gpui::test]
fn the_wheel_reaches_the_last_setting_of_a_category(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    settle(cx);
    scroll(ScrollDelta::Pixels(point(px(0.), px(-10_000.))), cx);
    settle(cx);
    let (reading, last) = view.update(cx, |view, cx| {
        let page = view.current.page;
        (
            view.reading,
            view.outline(cx)[0].pages[page].settings.len() - 1,
        )
    });
    assert_eq!(reading, last);
}

#[gpui::test]
fn a_clicked_setting_stays_current_until_the_wheel_moves(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    settle(cx);
    let spot = Spot {
        category: 0,
        page: 1,
    };
    view.update_in(cx, |view, window, cx| {
        view.show_setting(spot, 2, window, cx)
    });
    settle(cx);
    let shown =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, _| (view.current, view.reading));
    assert_eq!(shown(cx), (spot, 2));

    scroll(ScrollDelta::Pixels(point(px(0.), px(30.))), cx);
    settle(cx);
    assert_ne!(shown(cx), (spot, 2));
}

#[gpui::test]
fn a_category_heading_is_part_of_its_first_page(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    view.update_in(cx, |view, window, cx| view.show_category(1, window, cx));
    settle(cx);
    scroll(ScrollDelta::Pixels(point(px(0.), px(-1.))), cx);
    settle(cx);
    assert_eq!(
        current(&view, cx),
        Spot {
            category: 1,
            page: 0
        }
    );
}

#[gpui::test]
fn a_wheel_notch_glides_and_a_trackpad_moves_at_once(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    scroll(ScrollDelta::Lines(point(0., -2.)), cx);
    run_frames(cx, WHEEL_GLIDE / 3);
    let partway = offset(&view, cx);
    run_frames(cx, WHEEL_GLIDE);
    let done = offset(&view, cx);
    assert!(
        done < partway && partway < px(0.),
        "{partway:?} then {done:?}"
    );

    scroll(ScrollDelta::Pixels(point(px(0.), px(-30.))), cx);
    assert_eq!(offset(&view, cx), done - px(30.));
}

#[gpui::test]
fn clearing_a_search_goes_back_to_where_the_page_was(cx: &mut TestAppContext) {
    let (view, cx) = settings_window(cx);
    scroll(ScrollDelta::Pixels(point(px(0.), px(-300.))), cx);
    let before = offset(&view, cx);
    assert!(before < px(0.));

    let search = view.read_with(cx, |view, _| view.search.clone());
    search.update(cx, |input, cx| input.set_text("show", cx));
    cx.run_until_parked();
    assert_eq!(offset(&view, cx), px(0.));

    view.update_in(cx, |view, window, cx| view.dismiss(&Dismiss, window, cx));
    // The page is put back once every page is laid out again, a frame or two later.
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    assert_eq!(offset(&view, cx), before);
}

static LIST: settings::Category = settings::Category::new("Lists", "Listed everywhere");
static LIST_SETTING: settings::Setting<Vec<String>> = settings::Setting {
    key: "test.list",
    name: "Classpath",
    description: "",
    default: Vec::new(),
    control: settings::Control::Paths,
};

/// Settings on a page with a list, in the project's scope.
fn list_window(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (view, cx) = settings_window(cx);
    cx.update(|_, cx| {
        let page = settings::Page::new(&LIST, "Page");
        Settings::declare(page, [&LIST_SETTING as &dyn settings::AnySetting], cx);
    });
    let scope = Scope::Project(TARKKA);
    let place = Place::Setting {
        key: LIST_SETTING.key,
        scope,
    };
    view.update(cx, |view, cx| view.jump_to_place(place, cx));
    settle(cx);
    cx
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).expect(selector).center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

fn entries(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| LIST_SETTING.get_in(Scope::Project(TARKKA), cx))
}

#[gpui::test]
fn entries_are_typed_into_a_list_one_after_another_and_removed(cx: &mut TestAppContext) {
    let cx = list_window(cx);
    click("add-to-test.list", cx);
    cx.simulate_input("  libs/a.jar ");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("libs/b.jar");
    cx.simulate_keystrokes("enter enter");
    // One that's there already isn't added again.
    cx.simulate_input("libs/a.jar");
    cx.simulate_keystrokes("enter");
    assert_eq!(entries(cx), ["libs/a.jar", "libs/b.jar"]);
    // Escape closes the field, and leaves Settings open.
    settle(cx);
    assert!(cx.debug_bounds("setting-field").is_some());
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(cx.debug_bounds("setting-field").is_none());
    assert!(cx.debug_bounds("settings-page").is_some());
    click("remove-0", cx);
    assert_eq!(entries(cx), ["libs/b.jar"]);
}

#[gpui::test]
fn a_path_picked_in_the_project_is_kept_as_one_in_it(cx: &mut TestAppContext) {
    let cx = list_window(cx);
    click("add-to-test.list", cx);
    click("pick-files", cx);
    assert!(cx.did_prompt_for_paths());
    let root = std::path::Path::new(fixtures::TARKKA_ROOT);
    let outside = std::path::Path::new("/elsewhere/c.jar");
    cx.simulate_path_prompt_response(move |_| {
        Some(vec![root.join("libs").join("b.jar"), outside.to_path_buf()])
    });
    cx.run_until_parked();
    assert_eq!(entries(cx), ["libs/b.jar", outside.to_str().unwrap()]);
}

#[gpui::test]
fn a_path_picked_is_added_to_the_list_it_was_picked_for(cx: &mut TestAppContext) {
    let cx = list_window(cx);
    click("add-to-test.list", cx);
    click("pick-files", cx);
    // The field closes while the dialog is still open.
    click("setting-field", cx);
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(cx.debug_bounds("setting-field").is_none());
    let picked = std::path::Path::new("/elsewhere/c.jar");
    cx.simulate_path_prompt_response(move |_| Some(vec![picked.to_path_buf()]));
    cx.run_until_parked();
    assert_eq!(entries(cx), [picked.to_str().unwrap()]);
}
