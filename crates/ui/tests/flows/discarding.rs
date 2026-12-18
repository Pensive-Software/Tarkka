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
    "fuzzy.rs",
    "root.rs",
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

/// Shows `file` the way a user picks it, by its row in the Changes panel.
fn show(window: &mut Window, file: &str) {
    window.click(&format!("row:{file}"));
}

#[gpui::test]
fn undo_brings_a_discarded_file_back_and_shows_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    discard(&mut window, "palette.rs");
    assert!(!uncommitted(&app, "palette.rs"));
    assert!(window.shows_file("row.rs"), "the file under it isn't shown");
    assert_eq!(discards(&app), ["Discarded palette.rs"]);

    window.click("undo-discard");
    assert!(uncommitted(&app, "palette.rs"));
    assert!(window.shows_file("palette.rs"));
    assert!(!window.shows("undo-discard"));
}

#[gpui::test]
fn the_file_under_a_discarded_one_is_shown_or_else_the_one_above(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    show(&mut window, "colors.rs");
    discard(&mut window, "colors.rs");
    assert!(window.shows_file("fuzzy.rs"));

    show(&mut window, "design.md");
    discard(&mut window, "design.md");
    assert!(window.shows_file("root.rs"));
}

#[gpui::test]
fn discarding_the_one_open_file_shows_the_next_in_its_tab(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    show(&mut window, "colors.rs");
    window.click("close-tab:palette.rs");
    discard(&mut window, "colors.rs");
    let [tabs, _] = window.tab_rows(&FILES);
    assert_eq!(tabs, ["fuzzy.rs"]);
}

#[gpui::test]
fn discarding_a_file_that_isnt_shown_leaves_the_selection(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    show(&mut window, "colors.rs");
    discard(&mut window, "fuzzy.rs");
    assert!(!uncommitted(&app, "fuzzy.rs"));
    assert!(window.shows_file("colors.rs"));
    assert!(window.shows("row-selected:colors.rs"));
}

/// Discarding everything from the palette sets every file aside in one discard, which one Undo
/// brings back.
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
