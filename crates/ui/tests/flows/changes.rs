use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Projects, Staging, Trust,
    fixtures::{self, FailingRead, FakeGit, HARBOR, HARBOR_ROOT, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window};

/// How many steps the page of the tarkka sample's uncommitted changes has.
const CHANGES: usize = 11;

/// Stash, Pull and Pop show while nothing is conflicted, and leave once a conflict is, as after a
/// stash that popped with conflicts, since Git refuses each of them then.
#[gpui::test]
fn a_conflict_hides_what_git_would_refuse(cx: &mut TestAppContext) {
    let shown = |fixture: fn(&mut gpui::App) -> Projects, cx: &mut TestAppContext| {
        let mut window = App::on_fixture(fixture, cx).open(TARKKA);
        window.click("rail:Changes");
        ["Stash", "Pull", "Stashed(Pop)"].map(|control| window.shows(control))
    };
    let stashed = |cx: &mut gpui::App| fixtures::stashed_projects(|_| {}, cx);
    assert_eq!(shown(stashed, cx), [true; 3]);
    assert_eq!(shown(fixtures::stash_popped_projects, cx), [false; 3]);
}

const PALETTE: &str = "crates/components/src/palette.rs";

fn uncommitted(app: &App) -> Vec<PathBuf> {
    let changes = app.changes(TARKKA_ROOT);
    changes
        .uncommitted
        .iter()
        .map(|file| file.path.clone())
        .collect()
}

fn commit_button(staged: usize) -> String {
    format!("button:Commit {staged} files")
}

#[gpui::test]
fn staging_outside_tarkka_shows_when_the_window_is_focused_again(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let changes = app.changes(TARKKA_ROOT);
    let staged = changes.staged_count();
    let path = (changes.uncommitted.iter())
        .find(|file| file.staging() == Staging::Unstaged)
        .map(|file| file.path.clone())
        .expect("the sample leaves a file unstaged");
    assert!(window.shows(&commit_button(staged)));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.set_staged(root, Trust::Trusted, &[path], true).unwrap();
    });
    assert!(window.shows(&commit_button(staged)));

    window.activate();
    assert!(window.shows(&commit_button(staged + 1)));
}

#[gpui::test]
fn ctrl_shift_c_copies_the_hovered_path_and_says_so(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.hover("row:palette.rs");
    window.wait(Duration::from_millis(500));
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard().as_deref(), Some(PALETTE));
    assert!(window.shows("copied-path"));
}

#[gpui::test]
fn ctrl_shift_c_copies_nothing_once_a_key_hides_the_changes_panel(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.hover("row:palette.rs");
    window.wait(Duration::from_millis(500));
    window.press(Key::FilterFiles);
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard(), None);

    // Back on the Changes panel, the pointer rests on the rail rather than the row.
    window.click("rail:Changes");
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard(), None);
}

#[gpui::test]
fn ctrl_shift_c_copies_nothing_after_settings_with_the_pointer_elsewhere(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.hover("row:palette.rs");
    window.wait(Duration::from_millis(500));
    window.press(Key::OpenSettings);
    window.hover("settings-page");
    window.press(Key::Dismiss);
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard(), None);
}

#[gpui::test]
fn a_stash_sets_every_file_aside_and_pop_brings_them_back(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let before = uncommitted(&app);
    assert!(window.shows_page_at("palette.rs"), "the changes don't show");

    window.click("Stash");
    window.click("menu-item:Stash changes");
    assert_eq!(uncommitted(&app), Vec::<PathBuf>::new());
    assert!(
        !window.shows("tab:Uncommitted"),
        "the page of them stayed open"
    );
    assert_eq!(app.changes(TARKKA_ROOT).stashes.len(), 1);

    window.click("button:Pop");
    assert_eq!(uncommitted(&app), before);
    assert_eq!(app.changes(TARKKA_ROOT).stashes, []);
    assert!(window.shows("button:Popped"), "the row left without a word");
    window.wait(Duration::from_secs(1));
    assert!(window.shows("button:Popped"));
    window.wait(Duration::from_secs(2));
    assert!(!window.shows("button:Popped") && !window.shows("button:Pop"));
}

#[gpui::test]
fn popping_a_stash_that_was_dropped_elsewhere_says_why_it_failed(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("Stash");
    window.click("menu-item:Stash changes");
    let stash = app.changes(TARKKA_ROOT).stashes[0].sha.clone();
    let root = Path::new(TARKKA_ROOT);
    app.outside_tarkka(|git| git.drop_stash(root, Trust::Trusted, &stash).unwrap());

    window.click("button:Pop");
    assert!(window.shows("notice-tooltip:Couldn't pop stash"));
    window.wait(Duration::from_secs(3));
    assert!(!window.shows("Stashed(Pop)"));
}

#[gpui::test]
fn try_again_reads_the_changes_a_failed_read_left_out(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::Changes), cx);
    let mut window = app.open_changes(TARKKA);
    assert!(!window.shows("ring:stage-all"));

    app.outside_tarkka(|git| git.fail(None));
    window.click("icon-button:Try again");
    assert!(window.shows("ring:stage-all"));
    assert!(window.shows_page_at("palette.rs"), "the changes don't show");
}

#[gpui::test]
fn a_fix_for_git_runs_in_a_terminal_and_the_changes_are_read_again(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::NoGit), cx).with_shell();
    let mut window = app.open_changes(TARKKA);
    app.outside_tarkka(|git| git.fail(None));
    assert!(!window.shows("ring:stage-all"), "it was read unasked");

    window.click("icon-button:Run in terminal");
    assert!(window.focus_is_in(Area::Terminal));
    assert!(window.shows("ring:stage-all"));
}

/// A read already loading answers for the window too, so the window starts none of its own.
#[gpui::test]
fn a_window_waits_for_the_read_already_loading(cx: &mut TestAppContext) {
    let mut window = App::on_fixture(fixtures::loading_projects, cx).open(TARKKA);
    window.click("rail:Changes");
    assert!(!window.shows("ring:stage-all"), "a second read started");
}

#[gpui::test]
fn a_file_no_commit_has_is_offered_for_deletion(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.right_click("row:row.rs");
    assert!(window.shows("menu-item:Delete"));
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Discard changes"));
}

#[gpui::test]
fn only_a_file_thats_on_disk_opens_in_the_file_manager(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.right_click("row:fuzzy.rs");
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Open in Finder"), "it's deleted");
    window.press(Key::Dismiss);

    window.pick_in_menu("row:palette.rs", "Open in Finder");
    let palette = Path::new(TARKKA_ROOT).join(PALETTE);
    assert_eq!(window.in_file_manager(), Some(palette));
}

/// A rename on each side of a merge leaves the old path conflicted and gone.
#[gpui::test]
fn a_conflicted_file_opens_in_the_file_manager_while_its_on_disk(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(HARBOR);
    window.right_click("row:layout.rs");
    assert!(window.shows("menu-item:Open in Finder"));
    window.press(Key::Dismiss);

    window.deactivate();
    app.outside_tarkka(|git| git.lose_file(Path::new(HARBOR_ROOT), "src/gui/layout.rs"));
    window.activate();
    window.right_click("row:layout.rs");
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Open in Finder"));
}

#[gpui::test]
fn the_newest_commit_alone_offers_amend_and_undo(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let commits = app.changes(TARKKA_ROOT).commits;
    window.right_click(&format!("commit:{}", commits[1].title));
    assert!(!window.shows("menu-item:Amend commit…"));
    assert!(!window.shows("menu-item:Undo commit"));

    window.right_click(&format!("commit:{}", commits[0].title));
    assert!(window.shows("menu-item:Undo commit"));
    window.click("menu-item:Amend commit…");
    assert!(window.shows("amending"));
}

#[gpui::test]
fn the_more_button_offers_to_stash_or_discard_everything(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("Stash");
    assert!(window.shows("menu-item:Stash changes"));

    window.click("menu-item:Discard all changes");
    assert_eq!(uncommitted(&app), Vec::<PathBuf>::new());
    assert!(window.shows("undo-discard"), "it stashed instead");
}

#[gpui::test]
fn the_file_layout_picked_in_one_window_shows_in_every_other(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut tarkka = app.open_changes(TARKKA);
    let mut harbor = app.open_changes(HARBOR);
    assert!(!harbor.shows("row:src/gui"));
    tarkka.click("segment:Tree");
    assert!(tarkka.shows("row:theme/src"));
    assert!(harbor.shows("selected:Tree"));
    assert!(harbor.shows("row:src/gui"));
}

#[gpui::test]
fn the_file_layout_a_project_sets_changes_for_that_project_alone(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("changed_files = \"tree\"\n");
    app.project_settings(TARKKA, "changed_files = \"flat\"\n");
    let mut tarkka = app.open_changes(TARKKA);
    let mut harbor = app.open_changes(HARBOR);
    harbor.click("segment:Flat");
    tarkka.click("segment:Tree");
    assert!(tarkka.shows("selected:Tree"));
    assert!(harbor.shows("selected:Flat"));
}

#[gpui::test]
fn only_the_folders_down_to_the_file_being_read_stay_open(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.click("segment:Tree");
    assert!(window.shows("row-selected:palette.rs"));
    assert!(!window.shows("row:colors.rs"));

    window.click("row:theme/src");
    assert!(window.shows("row:palette.rs"), "opening one closed another");
    window.click("row:colors.rs");
    assert!(window.shows("row-selected:colors.rs"));
    assert!(!window.shows("row:palette.rs"));

    window.click("row:theme/src");
    assert!(!window.shows("row:colors.rs"));
    assert!(window.shows("row-selected:theme/src"));
}

#[gpui::test]
fn the_list_follows_the_file_being_read_in_a_short_window(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.resize(1000., 400.);
    let in_view = |window: &mut Window, row: &str| {
        let row = window.bounds(row);
        let (header, message) = (window.bounds("Push"), window.bounds("commit-message:"));
        row.top() >= header.bottom() && row.bottom() <= message.top()
    };
    assert!(!window.shows("row:design.md"));
    let step = |window: &mut Window, key| {
        window.press(key);
        window.wait(Duration::from_millis(400));
    };
    for _ in 0..CHANGES {
        step(&mut window, Key::StepForward);
    }
    assert!(in_view(&mut window, "row-selected:design.md"));
    for _ in 0..CHANGES {
        step(&mut window, Key::StepBack);
    }
    assert!(in_view(&mut window, "row-selected:palette.rs"));
}

#[gpui::test]
fn expand_lists_every_commit_and_collapse_the_first_few(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    let history = FakeGit::default().history(Path::new(TARKKA_ROOT), Trust::Trusted);
    let last = format!("commit:{}", history.unwrap().last().unwrap().title);
    assert!(!window.shows(&last));
    window.click("button:Expand");
    assert!(window.shows(&last));
    window.click("button:Collapse");
    assert!(!window.shows(&last));
}

#[gpui::test]
fn expanded_commits_are_read_again_only_once_the_branch_moves(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("button:Expand");
    app.outside_tarkka(|git| git.fail(Some(FailingRead::History)));
    window.click("ring:stage-all");
    assert!(!window.shows("toast"));
    window.click("input:Commit message");
    window.type_text("Take everything");
    window.press(Key::Commit);
    assert!(window.shows("toast:Couldn't read every commit"));
    assert!(window.shows("button:Collapse"), "the ones read before went");
}

#[gpui::test]
fn the_list_stays_folded_when_its_commits_cant_be_read(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::History), cx);
    let mut window = app.open_changes(TARKKA);
    window.click("button:Expand");
    assert!(window.shows("toast:Couldn't read every commit"));
    app.outside_tarkka(|git| git.fail(None));
    window.click("button:Expand");
    assert!(window.shows("button:Collapse"));
}

/// Further back than the list goes until it's expanded.
const FAR_BACK: &str = "fix: keep the caret in view while typing at the end";

#[gpui::test]
fn a_search_opens_commits_from_the_whole_history_until_escape(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let commit = format!("commit:{FAR_BACK}");
    let newest = format!("commit:{}", app.changes(TARKKA_ROOT).commits[0].title);
    assert!(window.shows(&newest) && !window.shows(&commit));
    window.press(Key::SearchCommits);
    window.type_text("typing caret");
    assert!(window.shows(&commit) && !window.shows(&newest));
    window.click(&commit);
    assert!(window.shows("tab-shown:Commit"));
    assert!(window.shows(&commit), "the search went");
    window.press(Key::Dismiss);
    assert!(window.shows(&newest) && !window.shows(&commit));
}

#[gpui::test]
fn any_commits_menu_copies_its_sha_and_opens_the_search(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let older = app.changes(TARKKA_ROOT).commits[1].clone();
    let row = format!("commit:{}", older.title);
    window.pick_in_menu(&row, "Copy SHA");
    assert_eq!(window.clipboard().as_deref(), Some(older.sha.as_str()));
    window.pick_in_menu(&row, "Search commits");
    window.type_text("caret");
    assert!(window.shows(&format!("commit:{FAR_BACK}")));
}

#[gpui::test]
fn a_search_reads_again_once_more_is_typed_after_a_failure(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::History), cx);
    let mut window = app.open_changes(TARKKA);
    window.press(Key::SearchCommits);
    assert!(window.shows("toast:Couldn't read every commit"));
    app.outside_tarkka(|git| git.fail(None));
    window.type_text("caret");
    assert!(window.shows(&format!("commit:{FAR_BACK}")));
}

#[gpui::test]
fn a_search_starts_at_its_first_commit_and_leaves_the_list_where_it_was(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.resize(1000., 400.);
    let newest = format!("commit:{}", app.changes(TARKKA_ROOT).commits[0].title);
    window.scroll("row:row.rs", 3.);
    let unsearched = window.bounds(&newest);

    window.press(Key::SearchCommits);
    // Every commit has it.
    window.type_text("e");
    let first = window.bounds(&newest);
    window.type_text("zzz");
    assert!(!window.shows(&newest));
    for _ in 0.."zzz".len() {
        window.press(Key::Backspace);
    }
    assert_eq!(window.bounds(&newest), first);
    window.type_text("zzz");
    window.press(Key::Dismiss);
    assert_eq!(window.bounds(&newest), unsearched);
}

#[gpui::test]
fn escape_leaves_a_search_that_isnt_showing(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.press(Key::SearchCommits);
    window.click("rail:Files");
    window.press(Key::Dismiss);
    window.click("rail:Changes");
    assert!(window.shows("icon-button:Close search"));
    window.press(Key::Dismiss);
    assert!(!window.shows("icon-button:Close search"));
}
