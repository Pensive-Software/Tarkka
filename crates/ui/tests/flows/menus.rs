use std::path::Path;

use gpui::TestAppContext;
use model::fixtures::{self, HARBOR, TARKKA};

use crate::driver::{App, Area, Key, Window};

/// Harbor's window on the worktrees agents left behind.
fn harbor(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::on_fixture(fixtures::leftover_projects, cx);
    let window = app.open(HARBOR);
    (app, window)
}

#[gpui::test]
fn each_part_of_the_title_bar_opens_its_menu_with_the_search_focused(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    for (crumb, menu, keyword) in [
        ("project", "menu:Project", "keyword:project:"),
        ("branch", "menu:Branch", "keyword:branch:"),
        ("worktrees", "menu:Worktrees", "keyword:worktree:"),
    ] {
        window.click(crumb);
        assert!(window.shows(menu));
        assert!(!window.shows(keyword));
        assert!(
            window.focus_is_in(Area::Palette),
            "{crumb}'s menu doesn't take what's typed"
        );
        assert!(!window.shows("palette"), "the palette covers the window");
        window.press(Key::Dismiss);
        assert!(!window.shows(menu));
    }
}

#[gpui::test]
fn a_click_outside_a_menu_closes_it_and_so_does_one_on_its_crumb(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("branch");
    window.click_at_pixels(900., 600.);
    assert!(!window.shows("menu:Branch"), "a click outside left it open");
    window.click("branch");
    window.click("branch");
    assert!(
        !window.shows("menu:Branch"),
        "a click on its crumb left it open"
    );
    window.click("branch");
    window.click("worktrees");
    assert!(window.shows("menu:Worktrees"));
}

#[gpui::test]
fn typing_in_the_branch_menu_finds_a_remote_branch_to_check_out(cx: &mut TestAppContext) {
    // Harbor is left merging, which Git won't switch branch in.
    let mut window = App::new(cx).open(TARKKA);
    window.click("branch");
    window.type_text("devtools");
    window.press(Key::Confirm);
    assert!(!window.shows("menu:Branch"));
    assert!(window.shows("branch:morgan/devtools-panel"));
}

#[gpui::test]
fn a_menus_command_goes_on_to_the_palettes_list_over_the_window(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("worktrees");
    // Up from the first row wraps to the last, the command under the rule.
    window.press(Key::Up);
    window.press(Key::Confirm);
    assert!(!window.shows("menu:Worktrees"));
    assert!(window.shows("keyword:worktree:"));
    assert!(window.shows("palette"), "the palette isn't drawn");
}

#[gpui::test]
fn the_worktree_menus_trash_deletes_a_merged_worktree(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    window.click("worktrees");
    // fix/tooltip-clip, the third row, is merged and has nothing uncommitted.
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    let repository = app.project_repository(HARBOR);
    let merged = Path::new("~/code/harbor-wt/tooltip-clip");
    assert!(
        !repository.worktrees.iter().any(|it| it.path == merged),
        "the worktree is still there"
    );
    assert!(window.shows("menu:Worktrees"));
}

#[gpui::test]
fn tab_in_a_menu_leaves_the_selected_row_selected(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("worktrees");
    window.press(Key::Down);
    window.press(Key::NextTab);
    window.press(Key::Confirm);
    assert!(window.shows("branch:agent/settings-search"));
}

#[gpui::test]
fn a_keyword_typed_in_a_menu_is_searched_for_as_typed(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("project");
    window.type_text("branch:");
    assert!(window.shows("menu:Project"));
    assert!(!window.shows("keyword:branch:"));
}
