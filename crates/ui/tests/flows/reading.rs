use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Staging, Trust,
    fixtures::{self, FAKE_SERVER, FailingRead, FakeGit, HARBOR, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

const COLORS: &str = "crates/theme/src/colors.rs";

fn tabs(window: &mut Window) -> Vec<&'static str> {
    let [tabs, _] = window.tab_rows(&["Uncommitted", "Commit", "palette.rs", "colors.rs"]);
    tabs
}

/// Writes a comment on the line that's picked, without sending it.
fn comment(window: &mut Window) {
    comment_saying("Why this one?", window);
}

pub(crate) fn comment_saying(text: &str, window: &mut Window) {
    window.type_text("c");
    window.type_text(text);
    window.press(Key::Commit);
}

fn commit(window: &mut Window) {
    window.click("input:Commit message");
    window.type_text("Commit from the view");
    window.press(Key::Commit);
}

#[gpui::test]
fn a_click_on_a_file_goes_to_it_on_the_one_page(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    assert!(window.shows_page_at("palette.rs"));
    for file in ["root.rs", "colors.rs"] {
        window.click(&format!("row:{file}"));
        assert!(window.shows_page_at(file), "{file}");
    }
    assert_eq!(tabs(&mut window), ["Uncommitted"]);
}

#[gpui::test]
fn the_changes_panel_follows_the_page_which_has_the_keyboard(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    for _ in 0..3 {
        window.press(Key::StepForward);
    }
    assert!(window.shows_page_at("row.rs"));
    window.click("row:palette.rs");
    for _ in 0..3 {
        window.press(Key::StepForward);
    }
    assert!(window.shows_page_at("row.rs"), "after a click beside it");
    window.scroll("content", 40.);
    assert!(!window.shows_page_at("row.rs"), "after the wheel");
}

#[gpui::test]
fn s_stages_the_file_being_read_and_the_page_stays_there(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let staging = |app: &App| {
        let changes = app.changes(TARKKA_ROOT);
        changes.file(Path::new(COLORS)).unwrap().staging()
    };
    window.click("row:colors.rs");
    assert_eq!(staging(&app), Staging::Unstaged);
    window.type_text("s");
    assert_eq!(staging(&app), Staging::Staged);
    assert!(window.shows_page_at("colors.rs"));
    window.type_text("s");
    assert_eq!(staging(&app), Staging::Unstaged);
}

#[gpui::test]
fn edit_opens_the_file_in_the_editor_beside_the_page(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.click("row:colors.rs");
    window.click("icon-button:Edit file");
    assert!(window.shows_file("colors.rs"));
    assert_eq!(tabs(&mut window), ["Uncommitted", "colors.rs"]);
}

#[gpui::test]
fn a_commit_has_a_page_of_its_own_until_it_s_undone(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    let row = format!("commit:{}", newest.title);
    window.click(&row);
    window.click("row:mod.rs");
    window.click("tab:Uncommitted");
    // Closed and opened again, it's where it was left.
    window.click(&row);
    window.click(&row);
    assert!(window.shows("tab-shown:Commit") && window.shows("row-selected:mod.rs"));
    assert_eq!(tabs(&mut window), ["Uncommitted", "Commit"]);

    window.pick_in_menu(&row, "Undo commit");
    assert_eq!(tabs(&mut window), ["Uncommitted"]);
}

/// The commit takes the staged row.rs and scope.rs.
#[gpui::test]
fn a_commit_takes_its_files_off_the_page_which_closes_with_the_last(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.click("row:row.rs");
    commit(&mut window);
    assert!(
        window.shows_page_at("colors.rs"),
        "the next file that's left"
    );
    window.click("ring:stage-all");
    commit(&mut window);
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
}

#[gpui::test]
fn a_page_with_a_comment_that_wasn_t_sent_stays_open(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    let row = format!("commit:{}", newest.title);
    window.click(&row);
    comment(&mut window);
    window.pick_in_menu(&row, "Undo commit");
    assert_eq!(tabs(&mut window), ["Uncommitted", "Commit"]);

    window.pick_in_palette("Stash changes");
    assert_eq!(tabs(&mut window), ["Uncommitted", "Commit"]);
    window.click("tab:Uncommitted");
    assert!(window.shows("button:Comments 1"));
}

#[gpui::test]
fn comments_are_back_on_their_own_page_when_it_opens_again(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment_saying("On what isn't committed", &mut window);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    let row = format!("commit:{}", newest.title);
    window.click(&row);
    comment_saying("On the commit", &mut window);
    // One page closes by hand, and the other as its project makes way.
    window.middle_click("tab:Commit");
    window.pick_in_palette("project:harbor");
    window.pick_in_palette("project:tarkka");

    window.click("rail:Changes");
    assert!(copied(&mut window).contains("On what isn't committed"));
    window.click(&row);
    assert!(copied(&mut window).contains("On the commit"));
}

/// Has another program commit everything, which Tarkka reads once its window is back in front.
fn commit_outside(app: &mut App, window: &mut Window) {
    let paths: Vec<_> = (app.changes(TARKKA_ROOT).uncommitted.iter())
        .map(|file| file.path.clone())
        .collect();
    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.set_staged(root, Trust::Trusted, &paths, true).unwrap();
        git.commit(root, Trust::Trusted, "All of it").unwrap();
    });
    window.activate();
}

/// The unsent comments of the uncommitted page, which must be the one tab open, as they're copied.
fn kept(window: &mut Window) -> String {
    assert_eq!(tabs(window), ["Uncommitted"]);
    copied(window)
}

/// The one unsent comment of the page that shows, as it's copied.
fn copied(window: &mut Window) -> String {
    window.click("button:Comments 1");
    window.click("button:Copy and discard 1");
    window.clipboard().unwrap()
}

#[gpui::test]
fn a_comment_being_written_is_kept_when_everything_is_committed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.type_text("c");
    window.type_text("Half a thou");
    commit_outside(&mut app, &mut window);
    assert!(kept(&mut window).contains("Half a thou"));
}

#[gpui::test]
fn a_comment_being_changed_is_kept_when_everything_is_committed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window);
    window.click("button:Edit");
    window.press(Key::SelectAll);
    window.type_text("Or that one?");
    commit_outside(&mut app, &mut window);
    let kept = kept(&mut window);
    assert!(kept.contains("Or that one?") && !kept.contains("Why this one?"));
}

/// Nothing is typed to take its place yet, so the comment stays as it was.
#[gpui::test]
fn a_comment_cleared_to_be_changed_is_kept_when_everything_is_committed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    comment(&mut window);
    window.click("button:Edit");
    window.press(Key::SelectAll);
    window.press(Key::Backspace);
    commit_outside(&mut app, &mut window);
    assert!(kept(&mut window).contains("Why this one?"));
}

#[gpui::test]
fn an_empty_comment_box_doesn_t_keep_the_page_open(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.type_text("c");
    assert!(window.shows("comment-box"));
    commit_outside(&mut app, &mut window);
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
}

#[gpui::test]
fn a_file_changed_outside_tarkka_joins_the_page_and_leaves_the_place(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("row:colors.rs");
    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.create_file(root, Path::new("crates/added.rs")).unwrap();
    });
    window.activate();
    assert!(window.shows_page_at("colors.rs"));
    window.click("row:added.rs");
    assert!(window.shows_page_at("added.rs"));
}

#[gpui::test]
fn try_again_reads_files_that_all_failed(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::Versions), cx);
    let mut window = app.open_changes(TARKKA);
    assert!(!window.shows("reading-file:palette.rs"));
    app.outside_tarkka(|git| git.fail(None));
    window.click("icon-button:Try again");
    assert!(window.shows("reading-file:palette.rs"));
}

#[gpui::test]
fn opening_a_commit_again_reads_it_again_when_it_couldnt_be(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::Commit), cx);
    let mut window = app.open_changes(TARKKA);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    let first = fixtures::commit_files(&newest.sha)[0].path.clone();
    let first = first.file_name().unwrap().to_string_lossy().into_owned();
    let (row, file) = (
        format!("commit:{}", newest.title),
        format!("reading-file:{first}"),
    );
    window.click(&row);
    assert!(window.shows("icon-button:Try again") && !window.shows(&file));
    app.outside_tarkka(|git| git.fail(None));
    // Closed and opened again.
    window.click(&row);
    window.click(&row);
    assert!(window.shows(&file));
}

/// None of the commits in an agent's worktree changes a file.
#[gpui::test]
fn a_commit_that_changes_nothing_opens_a_page_that_says_so(cx: &mut TestAppContext) {
    let mut window = App::on_git(FakeGit::with_leftovers(), cx).open_changes(HARBOR);
    window.press(Key::OpenPalette);
    window.type_text("worktree:settings-search");
    window.press(Key::Confirm);
    window.click("commit:Step 4");
    assert!(window.shows("no-files-changed"));
}

/// What's still open once a commit's page opened with tabs off, after `before` on the uncommitted
/// page.
fn left_open_without_tabs(
    before: impl FnOnce(&mut Window),
    cx: &mut TestAppContext,
) -> Vec<&'static str> {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    app.user_settings("editor.tabs = \"off\"\n");
    window.click("row:colors.rs");
    before(&mut window);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    window.click(&format!("commit:{}", newest.title));
    app.user_settings("editor.tabs = \"per_file\"\n");
    tabs(&mut window)
}

#[gpui::test]
fn with_tabs_off_a_page_takes_the_place_of_what_showed(cx: &mut TestAppContext) {
    assert_eq!(left_open_without_tabs(|_| {}, cx), ["Commit"]);
}

#[gpui::test]
fn with_tabs_off_a_page_keeps_one_with_an_unsent_comment(cx: &mut TestAppContext) {
    assert_eq!(
        left_open_without_tabs(comment, cx),
        ["Uncommitted", "Commit"]
    );
}

#[gpui::test]
fn only_files_that_came_on_screen_join_their_language_server(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_language_servers();
    let mut window = app.open(TARKKA);
    window.resize(1200., 500.);
    window.click("rail:Changes");
    let root = "crates/ui/src/root.rs";
    let palette = "crates/components/src/palette.rs";
    let server = app.language_server(TARKKA_ROOT, palette);
    assert_eq!(server.as_deref(), Some(FAKE_SERVER));
    assert_eq!(app.language_server(TARKKA_ROOT, root), None);
    window.click("row:root.rs");
    window.wait(Duration::from_millis(300));
    let server = app.language_server(TARKKA_ROOT, root);
    assert_eq!(server.as_deref(), Some(FAKE_SERVER));
}
