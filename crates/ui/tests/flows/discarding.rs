use gpui::TestAppContext;
use model::fixtures::{TARKKA, TARKKA_ROOT};

use crate::driver::{App, Window};

/// The tarkka sample's uncommitted files, in the order the Changes panel lists them. row.rs and
/// scope.rs are new, so they're deleted rather than discarded.
const FILES: [&str; 7] = [
    "palette.rs",
    "row.rs",
    "scope.rs",
    "colors.rs",
    "root.rs",
    "fuzzy.rs",
    "design.md",
];

fn discard(window: &mut Window, file: &str) {
    window.pick_in_menu(&format!("row:{file}"), "Discard changes");
}

fn uncommitted(app: &App, file: &str) -> bool {
    let changes = app.changes(TARKKA_ROOT);
    changes.uncommitted.iter().any(|it| it.path.ends_with(file))
}

/// What the discards so far set aside, newest first.
fn discards(app: &App) -> Vec<String> {
    let stashes = app.changes(TARKKA_ROOT).stashes;
    (stashes.iter())
        .filter(|stash| stash.message.starts_with("Discarded"))
        .map(|stash| stash.message.to_string())
        .collect()
}

fn show(window: &mut Window, file: &str) {
    window.click(&format!("row:{file}"));
}

#[gpui::test]
fn undo_brings_a_discarded_file_back_and_shows_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    discard(&mut window, "palette.rs");
    assert!(!uncommitted(&app, "palette.rs"));
    assert!(
        window.shows_page_at("row.rs"),
        "the file under it isn't shown"
    );
    assert_eq!(discards(&app), ["Discarded palette.rs"]);

    window.click("undo-discard");
    assert!(uncommitted(&app, "palette.rs"));
    assert!(window.shows_page_at("palette.rs"));
    assert!(!window.shows("undo-discard"));
}

#[gpui::test]
fn the_files_panel_follows_a_discard_and_its_undo(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "scope.rs");
    window.click("rail:Files");
    assert!(window.shows("row:row.rs"));

    window.click("rail:Changes");
    window.pick_in_menu("row:row.rs", "Delete file");
    window.click("rail:Files");
    assert!(window.shows("row:scope.rs"));
    assert!(!window.shows("row:row.rs"));

    window.click("rail:Changes");
    window.click("undo-discard");
    window.click("rail:Files");
    assert!(window.shows("row:row.rs"));
}

#[gpui::test]
fn the_file_under_a_discarded_one_is_shown_or_else_the_one_above(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    show(&mut window, "colors.rs");
    discard(&mut window, "colors.rs");
    assert!(window.shows_page_at("root.rs"));

    show(&mut window, "design.md");
    discard(&mut window, "design.md");
    assert!(window.shows_page_at("fuzzy.rs"));
}

#[gpui::test]
fn discarding_the_file_in_the_editor_closes_its_tab_and_shows_the_changes(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "colors.rs");
    discard(&mut window, "colors.rs");
    assert!(!window.shows("tab:colors.rs"));
    assert!(window.shows_page_at("palette.rs"));
}

#[gpui::test]
fn discarding_a_file_that_isnt_shown_leaves_the_selection(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    show(&mut window, "colors.rs");
    discard(&mut window, "fuzzy.rs");
    assert!(!uncommitted(&app, "fuzzy.rs"));
    assert!(window.shows_page_at("colors.rs"));
}

#[gpui::test]
fn discarding_everything_is_one_discard(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.pick_in_palette("discard all changes");
    assert_eq!(app.changes(TARKKA_ROOT).uncommitted.len(), 0);
    assert_eq!(discards(&app).len(), 1);

    window.click("undo-discard");
    assert_eq!(app.changes(TARKKA_ROOT).uncommitted.len(), FILES.len());
}
