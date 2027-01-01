use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend as _,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Window};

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
fn a_closed_readme_stays_closed_and_a_project_without_one_opens_on_nothing(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.activate();
    window.middle_click("tab:README.md");
    window.deactivate();
    window.activate();
    assert!(!window.shows("tab:README.md"));

    app.outside_tarkka(|git| git.lose_file(Path::new(TARKKA_ROOT), "README.md"));
    let mut window = app.open(TARKKA);
    window.activate();
    assert_eq!(window.count("tab-shown:"), 0);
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
