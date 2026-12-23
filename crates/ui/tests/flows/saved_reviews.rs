use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    GitBackend as _,
    fixtures::{FakeGit, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

const PALETTE: &str = "crates/components/src/palette.rs";
/// Long enough for what's on screen to count as read, and then for the page to be saved.
const A_WHILE: Duration = Duration::from_millis(2500);

/// Writes a comment on the line that's picked, which is line 4 of palette.rs on a page just opened.
fn comment(window: &mut Window, text: &str) {
    window.type_text("c");
    window.type_text(text);
    window.press(Key::Commit);
}

/// Opens the page of everything uncommitted again after its tab closed.
fn reopen(window: &mut Window) {
    window.click("row:palette.rs");
}

/// The page's one comment as it's copied, with where it is.
fn copied(window: &mut Window) -> String {
    window.click("button:Comments 1");
    window.click("button:Copy 1 as prompt");
    window.clipboard().unwrap()
}

/// How many files the page says are read.
fn files_read(window: &mut Window) -> usize {
    let read = (0..8).find(|read| window.shows(&format!("files-read:{read}")));
    read.expect("a page of 7 files shows")
}

/// Has another program change palette.rs.
fn change_palette(app: &mut App, change: impl FnOnce(String) -> String) {
    let text = change(app.file(TARKKA_ROOT, PALETTE));
    app.outside_tarkka(|git| {
        git.write_file(Path::new(TARKKA_ROOT), Path::new(PALETTE), &text)
            .unwrap();
    });
}

#[gpui::test]
fn a_page_opened_again_has_its_comments_and_what_was_read(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    window.wait(A_WHILE);
    let read = files_read(&mut window);
    assert!(read > 0);
    window.click("close-tab:Uncommitted");
    assert!(!window.shows("tab:Uncommitted"));

    reopen(&mut window);
    assert_eq!(files_read(&mut window), read);
    assert!(window.shows_page_at("palette.rs"));
    assert!(copied(&mut window).contains("palette.rs:4\n"));
    assert!(window.clipboard().unwrap().contains("Why this one?"));
}

#[gpui::test]
fn a_comment_being_written_comes_back_unsent_after_a_restart(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.type_text("c");
    window.type_text("Half a thou");
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(!window.shows("comment-box"));
    assert!(copied(&mut window).contains("Half a thou"));
}

/// Nothing is typed to take its place yet, so the comment stays as it was.
#[gpui::test]
fn a_comment_cleared_to_be_changed_is_there_after_a_restart(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    window.click("button:Edit");
    window.press(Key::SelectAll);
    window.press(Key::Backspace);
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(copied(&mut window).contains("Why this one?"));
}

#[gpui::test]
fn a_comment_that_was_deleted_stays_gone(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    window.wait(A_WHILE);
    window.click("button:Delete");
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(window.shows("button:Comments 0"));

    comment(&mut window, "Or this one?");
    app.restart();
    app.open_changes(TARKKA).click("button:Delete");
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(window.shows("button:Comments 0"), "one that was put back");
}

#[gpui::test]
fn a_comment_left_out_of_the_copy_stays_out(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    window.click("button:Comments 1");
    window.click("checkbox:include-all:All");
    app.restart();
    let mut window = app.open_changes(TARKKA);
    window.click("button:Comments 1");
    assert!(window.shows("checkbox:include-all:None"));
}

#[gpui::test]
fn a_commit_s_page_keeps_its_own_comments(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let newest = format!("commit:{}", app.changes(TARKKA_ROOT).commits[0].title);
    let mut window = app.open_changes(TARKKA);
    window.click(&newest);
    comment(&mut window, "In the commit");
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(window.shows("button:Comments 0"));
    window.click(&newest);
    assert!(copied(&mut window).contains("In the commit"));
}

#[gpui::test]
fn a_comment_goes_where_its_line_went_while_the_page_was_closed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    app.restart();
    change_palette(&mut app, |text| format!("// A new first line.\n{text}"));
    let mut window = app.open_changes(TARKKA);
    assert!(copied(&mut window).contains("palette.rs:5\n"));
    // Nothing changed on the page since, so what's saved is from before the line moved.
    app.restart();
    change_palette(&mut app, |text| format!("// Another.\n{text}"));
    let mut window = app.open_changes(TARKKA);
    assert!(copied(&mut window).contains("palette.rs:6\n"));
}

#[gpui::test]
fn a_comment_on_a_line_that_changed_while_the_page_was_closed_keeps_the_old_code(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    app.restart();
    change_palette(&mut app, |text| text.replace("matches: Vec", "hits: Vec"));
    let mut window = app.open_changes(TARKKA);
    let old_code = |copied: String| {
        copied.contains("(this code has changed since)")
            && copied.contains("+    pub matches: Vec<Range<usize>>,")
    };
    assert!(old_code(copied(&mut window)));
    app.restart();
    let mut window = app.open_changes(TARKKA);
    assert!(old_code(copied(&mut window)), "after another restart");
}

#[gpui::test]
fn a_file_that_changed_while_the_page_was_closed_is_unread(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.wait(A_WHILE);
    let before = files_read(&mut window);
    app.restart();
    // Of the same length, with as many changed lines.
    change_palette(&mut app, |text| {
        text.replace("matches: Vec", "matched: Vec")
    });
    let mut window = app.open_changes(TARKKA);
    assert_eq!(files_read(&mut window), before - 1);
}

#[gpui::test]
fn what_s_read_of_a_file_after_it_changed_stays_read(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.wait(A_WHILE);
    let before = files_read(&mut window);
    window.deactivate();
    change_palette(&mut app, |text| {
        text.replace("matches: Vec", "matched: Vec")
    });
    window.activate();
    assert_eq!(files_read(&mut window), before - 1);
    window.wait(A_WHILE);
    app.restart();
    assert_eq!(files_read(&mut app.open_changes(TARKKA)), before);
}

#[gpui::test]
fn opening_a_page_counts_as_using_what_s_saved_of_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.open_changes(TARKKA).wait(A_WHILE);
    app.restart();
    let restarted = app.now();
    app.open_changes(TARKKA);
    app.restart();
    app.forget_reviews(restarted);
    assert!(files_read(&mut app.open_changes(TARKKA)) > 0);
}

#[gpui::test]
fn closing_a_page_asks_first_when_its_comment_can_t_be_saved(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    app.fail_reviews(true);
    comment(&mut window, "Why this one?");
    window.click("close-tab:Uncommitted");
    window.click("button:Cancel");
    assert!(window.shows("button:Comments 1"));

    app.fail_reviews(false);
    window.click("close-tab:Uncommitted");
    assert!(!window.shows("tab:Uncommitted"), "once it can be saved");
    reopen(&mut window);
    assert!(window.shows("button:Comments 1"));

    app.fail_reviews(true);
    comment(&mut window, "And this?");
    window.click("close-tab:Uncommitted");
    window.click("confirm-warning");
    assert!(!window.shows("tab:Uncommitted"), "once told to");
}

#[gpui::test]
fn a_failed_save_says_so_once_until_one_works(cx: &mut TestAppContext) {
    const TOAST: &str = "toast:Couldn't save your comments";
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let toasts_after = |text: &str, window: &mut Window| {
        comment(window, text);
        window.wait(Duration::from_millis(1500));
        let toasts = window.shows(TOAST);
        if toasts {
            window.click("toast-close");
        }
        toasts
    };
    app.fail_reviews(true);
    assert!(toasts_after("One", &mut window));
    assert!(!toasts_after("Two", &mut window));
    app.fail_reviews(false);
    assert!(!toasts_after("Three", &mut window));
    app.fail_reviews(true);
    assert!(toasts_after("Four", &mut window));
}

#[gpui::test]
fn two_pages_that_can_t_be_saved_say_so_once(cx: &mut TestAppContext) {
    const TOAST: &str = "toast:Couldn't save your comments";
    let mut app = App::new(cx);
    let newest = format!("commit:{}", app.changes(TARKKA_ROOT).commits[0].title);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window, "Why this one?");
    window.click(&newest);
    comment(&mut window, "In the commit");
    window.open_in_editor("scope.rs");
    app.fail_reviews(true);
    // Has both pages save before either has failed.
    window.pick_in_menu("tab:scope.rs", "Close others");
    window.click("button:Cancel");
    assert!(window.shows(TOAST));
    window.click("toast-close");
    assert!(!window.shows(TOAST));
}

#[gpui::test]
fn a_failed_read_leaves_what_was_saved_alone(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    comment(&mut app.open_changes(TARKKA), "Why this one?");
    app.restart();
    app.fail_reviews(true);
    let mut window = app.open_changes(TARKKA);
    assert!(window.shows("toast:Couldn't read your saved comments"));
    app.fail_reviews(false);
    comment(&mut window, "Another");
    window.click("close-tab:Uncommitted");
    window.click("confirm-warning");
    reopen(&mut window);
    assert!(copied(&mut window).contains("Why this one?"));
}

#[gpui::test]
fn a_failed_save_with_no_comments_is_quiet_until_there_s_one(cx: &mut TestAppContext) {
    const TOAST: &str = "toast:Couldn't save your comments";
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    app.fail_reviews(true);
    window.wait(A_WHILE);
    assert!(files_read(&mut window) > 0);
    assert!(!window.shows(TOAST));
    comment(&mut window, "Why this one?");
    window.wait(Duration::from_millis(1500));
    assert!(window.shows(TOAST));
}

#[gpui::test]
fn closing_a_page_asks_only_about_comments_that_aren_t_on_disk(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    comment(&mut app.open_changes(TARKKA), "Why this one?");
    app.restart();
    // The comment moves, as it would again from what's on disk.
    change_palette(&mut app, |text| format!("// A new first line.\n{text}"));
    let mut window = app.open_changes(TARKKA);
    app.fail_reviews(true);
    window.click("close-tab:Uncommitted");
    assert!(!window.shows("tab:Uncommitted"));

    app.fail_reviews(false);
    reopen(&mut window);
    app.fail_reviews(true);
    window.click("button:Edit");
    window.type_text("Or ");
    window.press(Key::Commit);
    window.click("close-tab:Uncommitted");
    assert!(window.shows("confirm-warning"), "once it's changed");
}

#[gpui::test]
fn the_only_file_turned_binary_shows_with_its_comment_on_old_code(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::clean(), cx);
    change_palette(&mut app, |text| format!("// A new first line.\n{text}"));
    comment(&mut app.open_changes(TARKKA), "Why this one?");
    app.restart();
    app.outside_tarkka(|git| git.make_binary(Path::new(TARKKA_ROOT), Path::new(PALETTE)));
    let mut window = app.open_changes(TARKKA);
    assert!(window.shows("reading-file:palette.rs"));
    assert!(copied(&mut window).contains("(this code has changed since)"));
}
