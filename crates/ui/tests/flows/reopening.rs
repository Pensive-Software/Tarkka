//! The tabs a worktree had when it last showed, open again once it's shown again.

use std::{path::Path, sync::Arc};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Loss, Trust,
    fixtures::{FailingRead, FakeForge, FakeGit, FakeRecent, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Window};

/// The tarkka sample's uncommitted files but the last, which no commit changed.
const FILES: [&str; 4] = ["palette.rs", "row.rs", "scope.rs", "README.md"];
/// One of the sample's commits, and a file it changes.
const COMMIT: &str = "feat: add projects, worktrees and branches";
const IN_COMMIT: &str = "projects.rs";
const PALETTE: &str = "crates/components/src/palette.rs";

/// The tarkka sample with the four files open, the last shown.
fn four_open(app: &mut App) -> Window {
    let mut window = app.open_editor(TARKKA, FILES[0]);
    for file in &FILES[1..] {
        window.open_in_editor(file);
    }
    window
}

fn rows(window: &mut Window) -> [Vec<&'static str>; 2] {
    window.tab_rows(&FILES)
}

/// Shows another project in the window, and `meanwhile` happens before tarkka shows again.
fn leave_and_return(window: &mut Window, meanwhile: impl FnOnce()) {
    window.pick_in_palette("project:harbor");
    assert!(window.shows("project:harbor"));
    meanwhile();
    window.pick_in_palette("project:tarkka");
    assert!(window.shows("project:tarkka"));
}

/// Has `check` look at tarkka after another project showed, and then after Tarkka started again.
/// `leave` uses tarkka before each.
fn after_returning_and_relaunching(
    cx: &mut TestAppContext,
    leave: impl Fn(&mut Window),
    check: impl Fn(&mut Window),
) {
    let recent = Arc::new(FakeRecent::default());
    let mut app = App::new(cx).remembering_in(&recent);
    let mut window = app.open(TARKKA);
    window.activate();
    leave(&mut window);
    leave_and_return(&mut window, || {});
    check(&mut window);
    window.close();

    let mut window = App::new(cx).remembering_in(&recent).open(TARKKA);
    window.activate();
    check(&mut window);
}

/// Shows a linked worktree of tarkka and then its main one again, which keeps the panel.
fn visit_linked_worktree(window: &mut Window) {
    for branch in ["feat/palette-scopes", "feat/command-palette"] {
        window.pick_in_palette(&format!("worktree:{branch}"));
        assert!(window.shows(&format!("branch:{branch}")));
    }
}

#[gpui::test]
fn the_split_its_rows_and_the_tab_each_shows_come_back(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = four_open(&mut app);
    window.pick_in_menu("tab:scope.rs", "Split down");
    window.pick_in_menu("tab:README.md", "Move to the other half");
    window.click("tab:scope.rs");
    window.click("quiet-content");
    window.click("tab:palette.rs");
    let before = [vec!["palette.rs", "row.rs"], vec!["scope.rs", "README.md"]];
    assert_eq!(rows(&mut window), before);
    let edge = window.bounds("split-edge");

    leave_and_return(&mut window, || {});
    assert_eq!(rows(&mut window), before);
    assert!(window.shows_file("palette.rs"));
    assert!(window.shows("tab-quiet:scope.rs"));
    assert_eq!(window.bounds("split-edge"), edge);
}

#[gpui::test]
fn only_the_file_that_shows_is_read_until_another_is_picked(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = four_open(&mut app);
    leave_and_return(&mut window, || {});
    assert!(window.shows_file("README.md"));
    assert!(app.has_open(TARKKA_ROOT, "README.md"));
    assert!(!app.has_open(TARKKA_ROOT, PALETTE));
    window.click("tab:palette.rs");
    assert!(window.shows_file("palette.rs"));
    assert!(app.has_open(TARKKA_ROOT, PALETTE));
}

#[gpui::test]
fn a_file_gone_while_another_project_showed_closes_without_a_notice(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = four_open(&mut app);
    leave_and_return(&mut window, || {
        app.outside_tarkka(|git| {
            let root = Path::new(TARKKA_ROOT);
            git.delete_file(root, Trust::Trusted, Path::new("README.md"))
                .unwrap();
            git.commit(root, Trust::Trusted, "Delete the readme")
                .unwrap();
        })
    });
    assert_eq!(rows(&mut window)[0], FILES[..3]);
    assert!(window.shows_file("scope.rs"));
    assert_eq!(window.count("toast"), 0);
}

#[gpui::test]
fn files_gone_between_launches_are_left_out_without_a_notice(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.left_open(TARKKA_ROOT, &["gone.md", PALETTE, "README.md", "shown.md"]);
    let mut window = app.open(TARKKA);
    let files = ["gone.md", "palette.rs", "README.md", "shown.md"];
    assert_eq!(window.tab_rows(&files)[0], ["palette.rs", "README.md"]);
    assert!(window.shows_file("README.md"));
    assert_eq!(window.count("toast"), 0);
}

#[gpui::test]
fn a_tab_opens_when_its_clicked_though_the_files_cant_be_listed(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::Files), cx);
    app.left_open(TARKKA_ROOT, &[PALETTE, "crates/ui/src/root.rs"]);
    let mut window = app.open(TARKKA);
    window.click("tab:palette.rs");
    assert!(window.shows_file("palette.rs"));
}

#[gpui::test]
fn of_two_windows_the_one_whose_tabs_changed_last_is_remembered(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut first = app.open_editor(TARKKA, "palette.rs");
    let mut second = app.open_editor(TARKKA, "row.rs");
    // Reading the worktree again changes no tab here.
    first.activate();
    leave_and_return(&mut second, || {});
    assert_eq!(rows(&mut second)[0], ["palette.rs", "row.rs"]);
}

#[gpui::test]
fn a_worktree_whose_tabs_were_all_closed_comes_back_empty(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.middle_click("tab:Uncommitted");
    visit_linked_worktree(&mut window);
    assert!(!window.shows_page_at("palette.rs"));
}

#[gpui::test]
fn the_changes_come_back_over_the_files_when_they_showed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.open_in_editor("row.rs");
    window.click("tab:Uncommitted");
    visit_linked_worktree(&mut window);
    assert!(window.shows_page_at("palette.rs"));
    assert_eq!(rows(&mut window)[0], ["row.rs"]);
}

#[gpui::test]
fn a_markdown_file_left_side_by_side_comes_back_so(cx: &mut TestAppContext) {
    after_returning_and_relaunching(
        cx,
        |window| {
            window.click("row:README.md");
            window.click("segment:Side by side");
        },
        |window| assert!(window.shows_file("README.md") && window.shows("markdown-page")),
    );
}

#[gpui::test]
fn a_preview_tab_is_still_taken_by_the_next_file(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    app.user_settings("editor.tabs = \"preview\"\n");
    window.open_in_editor("row.rs");
    leave_and_return(&mut window, || {});
    window.open_in_editor("scope.rs");
    assert_eq!(rows(&mut window)[0], ["palette.rs", "scope.rs"]);
}

#[gpui::test]
fn with_tabs_off_since_a_split_comes_back_as_one_file(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = four_open(&mut app);
    window.pick_in_menu("tab:scope.rs", "Split right");
    leave_and_return(&mut window, || {
        app.user_settings("editor.tabs = \"off\"\n");
    });
    assert!(!window.shows("first-half"));
    assert!(window.shows("editor:scope.rs"));
}

#[gpui::test]
fn a_tab_behind_another_still_asks_about_its_unsaved_edits(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("editor.save = \"manual\"\n");
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("content");
    window.type_text("TYPED");
    window.open_in_editor("row.rs");
    leave_and_return(&mut window, || {});
    window.middle_click("tab:palette.rs");
    assert!(window.shows("confirm-warning"));
}

#[gpui::test]
fn a_file_opened_just_before_quitting_comes_back(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let mut app = App::new(cx).remembering_in(&recent);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("rail:Files");
    app.quit_right_after(|| window.click("row:README.md"));

    let mut window = App::new(cx).remembering_in(&recent).open(TARKKA);
    assert_eq!(rows(&mut window)[0], ["palette.rs", "README.md"]);
}

#[gpui::test]
fn pages_come_back_in_their_places_beside_the_changes(cx: &mut TestAppContext) {
    let commit = format!("commit:{COMMIT}");
    after_returning_and_relaunching(
        cx,
        |window| {
            window.click("rail:Changes");
            window.open_in_editor("row.rs");
            window.click(&commit);
        },
        |window| {
            let tabs = ["row.rs", "Uncommitted", "Commit"];
            assert_eq!(
                window.tab_rows(&tabs)[0],
                ["Uncommitted", "row.rs", "Commit"]
            );
            assert!(window.shows("rail-selected:Changes"));
            assert!(window.shows("tab-shown:Commit"));
            assert!(window.shows(&format!("reading-file:{IN_COMMIT}")));
            window.click("tab:Uncommitted");
            assert!(window.shows_page_at("palette.rs"));
            window.click("tab:Commit");
        },
    );
}

#[gpui::test]
fn changes_that_were_all_there_was_dont_give_way_to_the_readme(cx: &mut TestAppContext) {
    after_returning_and_relaunching(
        cx,
        |window| window.click("rail:Changes"),
        |window| {
            assert!(window.shows_page_at("palette.rs"));
            assert!(!window.shows("tab:README.md"));
        },
    );
}

#[gpui::test]
fn the_changes_dont_come_back_once_there_are_none(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let mut window = App::new(cx).remembering_in(&recent).open_changes(TARKKA);
    window.click(&format!("commit:{COMMIT}"));
    window.click("tab:Uncommitted");

    let mut app = App::new(cx).remembering_in(&recent);
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.stash(root, Trust::Trusted, "Later").unwrap()
    });
    let mut window = app.open(TARKKA);
    window.activate();
    assert!(!window.shows("tab:Uncommitted"));
    assert!(window.shows("tab-shown:Commit"));
}

#[gpui::test]
fn the_changes_wait_to_be_read_behind_another_tab(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let mut window = App::new(cx).remembering_in(&recent).open_changes(TARKKA);
    window.click(&format!("commit:{COMMIT}"));

    let mut app = App::new(cx).remembering_in(&recent);
    let mut window = app.open(TARKKA);
    assert!(window.shows("tab:Uncommitted"));
    assert!(!app.has_open(TARKKA_ROOT, PALETTE));
    window.click("tab:Uncommitted");
    assert!(window.shows_page_at("palette.rs"));
}

#[gpui::test]
fn changes_that_cant_be_read_keep_their_tab_and_can_be_tried_again(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    (App::new(cx).remembering_in(&recent)).open_changes(TARKKA);

    let git = FakeGit::failing(FailingRead::Changes);
    let mut app = App::on_git(git, cx).remembering_in(&recent);
    let mut window = app.open(TARKKA);
    // The Changes panel has a button to try again too.
    window.click("rail:Files");
    window.click("icon-button:Try again");
    assert!(window.shows("tab-shown:Uncommitted"));
    app.outside_tarkka(|git| git.fail(None));
    window.click("icon-button:Try again");
    assert!(window.shows("reading-file:palette.rs"));
}

#[gpui::test]
fn pull_requests_come_back_when_they_showed(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_forge(Arc::new(FakeForge::default()));
    let mut window = app.open(TARKKA);
    window.click("rail:Pull requests");
    leave_and_return(&mut window, || {});
    assert!(window.shows("rail-selected:Pull requests"));
}

#[gpui::test]
fn a_project_comes_back_at_the_worktree_it_was_left_on(cx: &mut TestAppContext) {
    let branch = "feat/palette-scopes";
    let recent = Arc::new(FakeRecent::default());
    let mut window = App::new(cx).remembering_in(&recent).open(TARKKA);
    window.pick_in_palette(&format!("worktree:{branch}"));
    leave_and_return(&mut window, || {});
    assert!(window.shows(&format!("branch:{branch}")));

    window.pick_in_palette("worktree:feat/command-palette");
    assert!(window.shows("branch:feat/command-palette"));
}

#[gpui::test]
fn a_project_left_on_a_worktree_deleted_since_comes_back_at_its_main_one(cx: &mut TestAppContext) {
    let branch = "feat/palette-scopes";
    let mut app = App::new(cx).remembering_in(&Arc::new(FakeRecent::default()));
    let mut window = app.open(TARKKA);
    window.pick_in_palette(&format!("worktree:{branch}"));
    leave_and_return(&mut window, || {
        app.outside_tarkka(|git| {
            let root = Path::new(TARKKA_ROOT);
            let repository = git.repository(root, Trust::Trusted).unwrap();
            let mut worktrees = repository.worktrees.iter();
            let left = worktrees.find(|it| it.head.name() == branch).unwrap();
            git.remove_worktree(root, Trust::Trusted, &left.path, Loss::Accept)
                .unwrap();
        })
    });
    assert!(window.shows("branch:feat/command-palette"));
}
