use std::{path::Path, sync::Arc, time::Duration};

use gpui::{TestAppContext, point};
use model::{
    GitBackend as _,
    fixtures::{FakeForge, FakeGit, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window, px};

const PAGE: &str = "markdown-page";

/// Whether the file `name` shows as a page.
fn shows_page_of(window: &mut Window, name: &str) -> bool {
    window.shows(&format!("tab-shown:{name}")) && window.shows(PAGE)
}

#[gpui::test]
fn a_project_opens_on_its_readme_until_something_else_is_picked(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    assert!(shows_page_of(&mut window, "README.md"));
    window.click("rail:Changes");
    assert!(window.shows_page_at("palette.rs"));
    assert!(!window.shows("tab:README.md"), "it stayed behind");

    let mut window = app.open(TARKKA);
    window.open_in_editor("palette.rs");
    assert!(window.shows_file("palette.rs"));
    assert!(!window.shows("tab:README.md"), "it stayed behind");
}

#[gpui::test]
fn a_readme_typed_in_keeps_its_tab(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("editor.save = \"manual\"\n");
    let mut window = app.open(TARKKA);
    window.click("segment:Text");
    assert!(window.focus_is_in(Area::Editor));
    window.type_text("typed");
    window.click("rail:Changes");
    assert!(window.shows_page_at("palette.rs"));
    assert!(window.shows("tab:README.md"));
}

#[gpui::test]
fn a_readme_stays_beside_changes_when_there_are_none(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::clean(), cx);
    let mut window = app.open_changes(TARKKA);
    assert!(shows_page_of(&mut window, "README.md"));
}

#[gpui::test]
fn a_readme_the_user_picks_keeps_its_tab(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.click("row:README.md");
    window.open_in_editor("palette.rs");
    assert!(window.shows("tab:README.md"));
}

#[gpui::test]
fn a_file_left_open_shows_again_without_the_readme(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.click("row:AGENTS.md");
    let mut window = app.open(TARKKA);
    assert!(shows_page_of(&mut window, "AGENTS.md"));
    assert!(!window.shows("tab:README.md"));
}

#[gpui::test]
fn changes_take_the_place_of_a_readme_that_was_only_reopened(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.open(TARKKA);
    let mut window = app.open(TARKKA);
    assert!(shows_page_of(&mut window, "README.md"));
    window.click("rail:Changes");
    assert!(window.shows_page_at("palette.rs"));
    assert!(!window.shows("tab:README.md"));
}

#[gpui::test]
fn space_scrolls_the_readme_a_project_opens_on(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.outside_tarkka(|git| {
        let text = format!("![A ferry](ferry.png)\n\n{}", "Words\n\n".repeat(200));
        let root = Path::new(TARKKA_ROOT);
        git.write_file(root, Path::new("README.md"), text.as_bytes())
            .unwrap();
    });
    let mut window = app.open(TARKKA);
    window.activate();
    assert!(window.shows("image"));
    window.press(Key::StepForward);
    window.wait(Duration::from_secs(1));
    assert!(!window.shows("image"));
}

#[gpui::test]
fn a_closed_readme_stays_closed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.middle_click("tab:README.md");
    let mut window = app.open(TARKKA);
    assert!(!window.shows("tab:README.md"));
}

#[gpui::test]
fn a_project_without_a_readme_opens_on_nothing(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.outside_tarkka(|git| git.lose_file(Path::new(TARKKA_ROOT), "README.md"));
    let mut window = app.open(TARKKA);
    assert!(!window.shows(PAGE));
}

#[gpui::test]
fn a_file_opens_as_a_page_from_files_and_as_its_changes_from_changes(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    // The first file on the page is the one being read.
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.write_file(root, Path::new("AGENTS.md"), b"Words\n")
            .unwrap();
    });
    let mut window = app.open_changes(TARKKA);
    window.click("icon-button:Edit file");
    assert!(window.shows_file("AGENTS.md") && !window.shows(PAGE));
    window.click("segment:Page");
    assert!(shows_page_of(&mut window, "AGENTS.md"));

    window.click("rail:Files");
    window.click("row:README.md");
    assert!(shows_page_of(&mut window, "README.md"));
}

/// A page of guide.md, which holds `text`.
fn guide(text: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    app.user_settings("editor.save = \"manual\"\n");
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.write_file(root, Path::new("guide.md"), text.as_bytes())
            .unwrap();
    });
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("row:guide.md");
    assert!(shows_page_of(&mut window, "guide.md"));
    (app, window)
}

#[gpui::test]
fn the_page_shows_edits_that_arent_saved(cx: &mut TestAppContext) {
    let (app, mut window) = guide("Words\n", cx);
    assert!(!window.shows("image"));
    window.click("segment:Text");
    window.type_text("![A ferry](ferry.png)");
    window.click("segment:Page");
    assert!(window.shows("image"));
    assert_eq!(app.file(TARKKA_ROOT, "guide.md"), "Words\n");
}

#[gpui::test]
fn a_page_longer_than_the_window_opens_at_its_start(cx: &mut TestAppContext) {
    let text = format!("![A ferry](ferry.png)\n\n{}", "Words\n\n".repeat(200));
    let (_, mut window) = guide(&text, cx);
    assert!(window.shows("image"));
}

#[gpui::test]
fn page_up_from_the_end_goes_up_a_whole_page(cx: &mut TestAppContext) {
    let words = |times| "Words\n\n".repeat(times);
    let text = format!("{}![A ferry](ferry.png)\n\n{}", words(200), words(50));
    let (_, mut window) = guide(&text, cx);
    window.wait(Duration::from_secs(1));
    window.press(Key::PageEnd);
    assert!(!window.shows("image"));
    window.press(Key::StepBack);
    window.wait(Duration::from_secs(1));
    assert!(window.shows("image"));
}

#[gpui::test]
fn a_link_opens_the_file_it_names_and_none_outside_the_project(cx: &mut TestAppContext) {
    let words = "the whole of this line is one link, long enough to reach past its middle";
    for (to, opens) in [
        ("docs/design.md", "design.md"),
        ("../secret.md", "guide.md"),
    ] {
        let (_, mut window) = guide(&format!("[{words}]({to})\n"), cx);
        let middle = window.bounds(PAGE).size.width / 2.;
        window.click_inside(PAGE, middle.into(), 32.);
        assert!(shows_page_of(&mut window, opens), "{to}");
        let refused = window.shows(&format!("toast:Couldn't open {to}"));
        assert_eq!(refused, opens == "guide.md", "{to}");
    }
}

#[gpui::test]
fn an_image_on_the_web_is_read_through_the_forge(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut app = App::new(cx).with_forge(forge.clone());
    let badge = "https://harbor.example/badge.png";
    app.outside_tarkka(|git| {
        let text = format!("![Passing]({badge})\n");
        git.write_file(
            Path::new(TARKKA_ROOT),
            Path::new("README.md"),
            text.as_bytes(),
        )
        .unwrap();
    });
    app.open(TARKKA);
    assert_eq!(forge.images_read(), [badge]);
}

#[gpui::test]
fn what_is_under_an_image_stays_put_as_it_loads(cx: &mut TestAppContext) {
    let words = |times| "Words\n\n".repeat(times);
    let under = "<details><summary>Under</summary>Words</details>";
    let text = format!(
        "{}![A ferry](ferry.png)\n\n{under}\n\n{}",
        words(50),
        words(50)
    );
    let (mut app, mut window) = guide(&text, cx);
    app.outside_tarkka(|git| {
        let image = include_bytes!("../../../model/src/fixtures/pictures/ours.png");
        git.write_file(Path::new(TARKKA_ROOT), Path::new("ferry.png"), image)
            .unwrap();
    });
    window.wait(Duration::from_secs(1));
    window.press(Key::PageEnd);
    let (mut last, mut loaded) = (None, false);
    // From the end to well past the image.
    for _ in 0..60 {
        window.scroll(PAGE, -1.);
        let now = (window.shows("section:Under")).then(|| window.bounds("section:Under").top());
        if let (Some(last), Some(now)) = (last, now) {
            assert!(now - last < px(50.), "it went from {last} to {now}");
        }
        last = now;
        loaded |= window.shows("image") && window.bounds("image").size.height > px(50.);
    }
    assert!(loaded);
}

#[gpui::test]
fn side_by_side_the_page_follows_the_typing_and_the_edge_between_them_drags(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = guide("Words\n", cx);
    window.click("segment:Side by side");
    assert!(shows_page_of(&mut window, "guide.md") && window.shows_file("guide.md"));
    assert!(window.focus_is_in(Area::Editor));
    window.type_text("![A ferry](ferry.png)");
    assert!(window.shows("image"));

    let before = window.bounds("text-pane").size.width;
    let edge = window.bounds("page-edge").center();
    window.drag("page-edge", point(edge.x - px(100.), edge.y));
    assert!(window.bounds("text-pane").size.width < before);
    window.click("segment:Text");
    assert!(!window.shows(PAGE));
}

#[gpui::test]
fn typing_in_a_long_list_leaves_the_page_where_it_was(cx: &mut TestAppContext) {
    let text = format!("{}- ![A ferry](ferry.png)\n", "- Words\n".repeat(200));
    let (_, mut window) = guide(&text, cx);
    window.click("segment:Side by side");
    window.scroll(PAGE, 60.);
    let before = window.bounds("image").top();
    window.press(Key::Down);
    window.type_text("a");
    let moved = window.bounds("image").top() - before;
    assert!(moved.abs() < px(50.), "it moved by {moved}");
}

/// guide.md side by side, and AGENTS.md in a tab after it, which shows.
fn guide_side_by_side_and_agents(cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = guide("Words\n", cx);
    window.click("segment:Side by side");
    window.double_click("tab:guide.md");
    window.click("row:AGENTS.md");
    assert!(window.shows("tab:guide.md"));
    (app, window)
}

#[gpui::test]
fn in_a_split_each_half_has_an_edge_of_its_own(cx: &mut TestAppContext) {
    let (_, mut window) = guide_side_by_side_and_agents(cx);
    window.click("segment:Side by side");
    window.pick_in_menu("tab:AGENTS.md", "Split right");
    let edges = ["page-edge", "second-page-edge"];
    let [unused, used] = edges.map(|edge| window.bounds(edge).center());

    window.drag("page-edge", point(unused.x - px(60.), unused.y));
    assert!(window.bounds("page-edge").center().x < unused.x - px(30.));
    assert_eq!(window.bounds("second-page-edge").center(), used);
    window.double_click("page-edge");
    assert_eq!(window.bounds("page-edge").center(), unused);
}

#[gpui::test]
fn closing_a_tab_whose_page_has_the_keyboard_gives_it_to_the_next(cx: &mut TestAppContext) {
    let (_, mut window) = guide_side_by_side_and_agents(cx);
    window.click("segment:Text");
    window.click("tab:guide.md");
    window.click(PAGE);
    assert!(!window.focus_is_in(Area::Editor));
    window.middle_click("tab:guide.md");
    assert!(window.shows_file("AGENTS.md"));
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn in_a_narrow_window_blame_and_the_modes_make_way_for_the_switch(cx: &mut TestAppContext) {
    let (_, mut window) = guide("Words\n", cx);
    window.click("segment:Side by side");
    assert!(window.shows("icon-button:Blame") && window.shows("segment:Changes"));
    window.resize(580., 800.);
    assert!(!window.shows("icon-button:Blame") && !window.shows("segment:Changes"));
    assert!(window.bounds("segment:Page").right() <= px(580.));
    window.resize(1200., 800.);
    assert!(window.shows("icon-button:Blame") && window.shows("segment:Changes"));
}
