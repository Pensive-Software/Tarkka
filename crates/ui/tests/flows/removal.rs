use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    GitBackend as _,
    fixtures::{self, FakeGit, HARBOR, RefusedWrite},
};

use crate::driver::{App, Key, Window};

/// The branch crumb of harbor's main worktree.
const ROOT_CRUMB: &str = "branch:morgan/ui-scaling";
/// On `fix/tooltip-clip`, which is merged and has nothing uncommitted. The list's third row.
const MERGED: &str = "~/code/harbor-wt/tooltip-clip";
/// On `agent/settings-search`, with uncommitted files and commits master lacks. The second.
const SEARCH: &str = "~/code/harbor-wt/settings-search";

/// On `agent/keymap-export`, which is merged and has an uncommitted file. The list's fourth row.
const KEYMAP: &str = "~/code/harbor-wt/keymap-export";

/// How long a deleted worktree's row takes to fold shut.
const FOLDS_IN: Duration = Duration::from_millis(400);

/// Harbor's window on the worktrees agents left behind.
fn harbor(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::on_fixture(fixtures::leftover_projects, cx);
    let window = app.open(HARBOR);
    (app, window)
}

fn list_worktrees(window: &mut Window) {
    window.press(Key::OpenPalette);
    window.type_text("worktree:");
}

type Open = fn(&mut Window);

/// The two places that list worktrees to delete, the palette and the title bar's menu: how each
/// opens, and what it's drawn as.
const PLACES: [(Open, &str); 2] = [
    (list_worktrees, "palette"),
    (|window| window.click("worktrees"), "menu:Worktrees"),
];

/// Clicks the trash of the row numbered `row`, which shows while the pointer is over it.
fn click_trash(window: &mut Window, row: usize) {
    window.hover(&format!("palette-entry-{row}"));
    window.click("confirm:Delete worktree");
}

/// Whether harbor still has a worktree at `folder`, and a branch named `branch`.
fn has(app: &App, folder: &str, branch: &str) -> (bool, bool) {
    let repository = app.project_repository(HARBOR);
    let worktree = (repository.worktrees.iter()).any(|it| it.path == Path::new(folder));
    let branch = repository.branches.iter().any(|it| it.name == branch);
    (worktree, branch)
}

#[gpui::test]
fn a_merged_worktree_asks_and_goes_with_its_branch_and_the_list_stays_open(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (true, true));
    window.press(Key::Confirm);
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (false, false));
    // The list shows it going, so nothing toasts.
    assert!(!window.shows("toast"));
    assert!(window.shows("palette"));
}

#[gpui::test]
fn a_worktree_with_uncommitted_files_asks_and_goes_on_enter(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));

    // Esc takes the question back and leaves the palette open, so Enter would switch.
    window.press(Key::Dismiss);
    assert!(window.shows("palette"));

    window.press(Key::DeleteRow);
    window.press(Key::Confirm);
    // Its branch has commits master lacks, so it stays.
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (false, true));
    assert!(!window.shows("toast"));
    assert!(window.shows(ROOT_CRUMB), "Enter switched worktree");
}

#[gpui::test]
fn a_deleted_worktrees_row_folds_shut_and_the_branch_it_kept_opens_below(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    list_worktrees(&mut window);
    let before = window.count("palette-entry-");

    window.press(Key::Down);
    window.press(Key::DeleteRow);
    window.press(Key::Confirm);
    // Its row stays where it was while it folds shut, and the branch it kept opens below.
    assert_eq!(window.count("palette-entry-"), before + 1);

    window.wait(FOLDS_IN);
    assert_eq!(window.count("palette-entry-"), before);
    assert!(window.shows("palette-row:agent/settings-search"));
}

#[gpui::test]
fn moving_off_a_row_that_asks_takes_the_question_back(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    for key in [Key::Down, Key::DeleteRow, Key::Down, Key::Up, Key::Confirm] {
        window.press(key);
    }
    // Enter switched to it, as on any row.
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));
    assert!(window.shows("branch:agent/settings-search"));
}

#[gpui::test]
fn a_click_off_the_question_only_takes_it_back(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    // On the row that asks, then on the one below it.
    for row in ["palette-entry-1", "palette-entry-2"] {
        window.press(Key::DeleteRow);
        window.click_start(row);
        assert!(window.shows(ROOT_CRUMB), "clicking {row}");
        assert!(window.shows("palette"));
    }

    // With the question taken back, a click opens the row as usual.
    window.click_start("palette-entry-1");
    assert!(window.shows("branch:agent/settings-search"));
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));
}

#[gpui::test]
fn the_trash_asks_and_a_second_click_deletes_without_opening_the_row(cx: &mut TestAppContext) {
    // One with uncommitted files, and one with nothing to lose.
    let rows = [(1, SEARCH), (2, MERGED)];
    for ((list, shown), (row, folder)) in
        PLACES.into_iter().flat_map(|it| rows.map(|row| (it, row)))
    {
        let (app, mut window) = harbor(cx);
        list(&mut window);
        click_trash(&mut window, row);
        assert!(window.shows(ROOT_CRUMB), "the first click opened {folder}");
        assert!(has(&app, folder, "").0, "{folder} went without asking");
        window.click("confirm:Delete?");
        assert!(window.shows(ROOT_CRUMB), "the second click opened {folder}");
        assert!(!has(&app, folder, "").0);
        assert!(window.shows(shown), "the list closed");
    }
}

#[gpui::test]
fn a_merged_branch_asks_before_it_goes(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.type_text("crash-on-resize");
    window.press(Key::DeleteRow);
    assert!(has(&app, "", "fix/crash-on-resize").1);
    window.press(Key::Confirm);
    assert!(!has(&app, "", "fix/crash-on-resize").1);
}

#[gpui::test]
fn a_question_follows_its_row_when_the_list_moves(cx: &mut TestAppContext) {
    let answers: [fn(&mut Window); 2] = [
        |window| window.click("confirm:Delete?"),
        |window| window.press(Key::Confirm),
    ];
    for ((list, _), answer) in PLACES.into_iter().flat_map(|it| answers.map(|by| (it, by))) {
        let (mut app, mut window) = harbor(cx);
        list(&mut window);
        click_trash(&mut window, 3);

        // Another window deletes a worktree listed above it.
        let mut other = app.open(HARBOR);
        list_worktrees(&mut other);
        for key in [Key::Down, Key::DeleteRow, Key::Confirm] {
            other.press(key);
        }
        assert!(!has(&app, SEARCH, "agent/settings-search").0);
        window.wait(FOLDS_IN);

        answer(&mut window);
        assert!(!has(&app, KEYMAP, "agent/keymap-export").0);
        assert!(window.shows(ROOT_CRUMB), "it opened a row instead");
    }
}

#[gpui::test]
fn a_question_stays_when_its_worktree_changes(cx: &mut TestAppContext) {
    for (list, _) in PLACES {
        let mut app = App::on_git(FakeGit::with_leftovers(), cx);
        let mut window = app.open(HARBOR);
        window.activate();
        list(&mut window);
        click_trash(&mut window, 1);

        app.outside_tarkka(|git| {
            git.create_file(Path::new(SEARCH), Path::new("more.md"))
                .unwrap()
        });
        // Tarkka reads the worktrees again when the user comes back to it.
        window.deactivate();
        window.activate();
        window.click("confirm:Delete?");
        assert!(!has(&app, SEARCH, "agent/settings-search").0);
    }
}

#[gpui::test]
fn the_list_knows_of_files_made_since_the_worktrees_were_read(cx: &mut TestAppContext) {
    for (list, _) in PLACES {
        let mut app = App::on_git(FakeGit::with_leftovers(), cx);
        let mut window = app.open(HARBOR);
        app.outside_tarkka(|git| {
            git.create_file(Path::new(MERGED), Path::new("new.md"))
                .unwrap()
        });
        list(&mut window);
        click_trash(&mut window, 2);
        window.click("confirm:Delete?");
        assert!(!has(&app, MERGED, "fix/tooltip-clip").0);
        assert!(!window.shows("toast"), "Git refused to delete it");
    }
}

#[gpui::test]
fn enter_is_no_answer_once_the_row_that_asked_is_gone(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::DeleteRow);

    // Another window deletes it first, so the merged worktree takes its row.
    let mut other = app.open(HARBOR);
    list_worktrees(&mut other);
    other.press(Key::Down);
    other.press(Key::DeleteRow);
    other.press(Key::Confirm);
    assert!(!has(&app, SEARCH, "agent/settings-search").0);

    window.press(Key::Confirm);
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (true, true));
    assert!(
        window.shows("branch:fix/tooltip-clip"),
        "Enter didn't switch"
    );
}

#[gpui::test]
fn a_delete_in_an_untrusted_repository_goes_ahead_once_its_trusted(cx: &mut TestAppContext) {
    for (list, shown) in PLACES {
        let (mut app, mut window) = harbor(cx);
        app.trust_none();
        // Not now, so the list opens.
        window.press(Key::Dismiss);
        list(&mut window);
        click_trash(&mut window, 1);
        window.click("confirm:Delete?");
        assert!(window.shows("trust-repository"));
        assert!(has(&app, SEARCH, "agent/settings-search").0);

        window.click("trust-repository");
        assert!(!has(&app, SEARCH, "agent/settings-search").0);
        assert!(window.shows(shown), "the list doesn't show it going");
    }
}

#[gpui::test]
fn a_shortcut_while_the_trust_dialog_asks_doesnt_change_the_list_that_comes_back(
    cx: &mut TestAppContext,
) {
    let (mut app, mut window) = harbor(cx);
    app.trust_none();
    window.press(Key::Dismiss);
    list_worktrees(&mut window);
    click_trash(&mut window, 1);
    window.click("confirm:Delete?");
    window.press(Key::SwitchBranch);
    window.click("trust-repository");
    window.hover("palette-entry-2");
    assert!(
        window.shows("confirm:Delete worktree"),
        "it came back as another list"
    );
}

#[gpui::test]
fn not_now_drops_the_delete_that_asked_for_trust(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    app.trust_none();
    window.press(Key::Dismiss);
    list_worktrees(&mut window);
    for key in [Key::Down, Key::DeleteRow, Key::Confirm] {
        window.press(key);
    }
    window.press(Key::Dismiss);
    window.click("restricted");
    window.click("trust-repository");
    assert!(!window.shows("restricted"));
    assert!(has(&app, SEARCH, "agent/settings-search").0);
}

#[gpui::test]
fn a_window_on_a_worktree_that_is_deleted_moves_to_the_main_one(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::Confirm);
    assert!(window.shows("branch:fix/tooltip-clip"));

    // As another window's list deletes it.
    let mut other = app.open(HARBOR);
    list_worktrees(&mut other);
    for key in [Key::Down, Key::Down, Key::DeleteRow, Key::Confirm] {
        other.press(key);
    }
    assert!(window.shows(ROOT_CRUMB));
    assert!(window.shows("toast:Worktree deleted"));
}

/// Harbor's window on what agents left behind, under `save`, the user's setting for saving.
fn harbor_saving(save: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::on_git(FakeGit::with_leftovers(), cx);
    app.user_settings(&format!("editor.save = \"{save}\"\n"));
    let window = app.open(HARBOR);
    (app, window)
}

fn switch_to(window: &mut Window, worktree: &str) {
    list_worktrees(window);
    window.type_text(worktree);
    window.press(Key::Confirm);
}

/// Shows [`MERGED`] and types in its README.
fn type_in_merged(window: &mut Window) {
    switch_to(window, "tooltip-clip");
    window.open_in_editor("README.md");
    window.click("content");
    window.type_text("TYPED");
}

#[gpui::test]
fn a_worktree_with_unsaved_edits_is_marked_and_goes_once_asked(cx: &mut TestAppContext) {
    // Auto saves on the way out, so only a save that fails leaves the edits behind.
    for (save, refused) in [("manual", None), ("auto", Some(RefusedWrite::Save))] {
        let (mut app, mut window) = harbor_saving(save, cx);
        type_in_merged(&mut window);
        app.outside_tarkka(|git| git.refuse_writes(refused));
        switch_to(&mut window, "ui-scaling");
        list_worktrees(&mut window);
        click_trash(&mut window, 2);
        assert!(window.shows("palette-mark:1 unsaved"), "{save}");
        window.click("confirm:Delete?");
        assert!(!has(&app, MERGED, "").0, "{save}");
        // Its toast would cover the next window's switch to the text.
        window.wait(Duration::from_secs(30));
    }
}

#[gpui::test]
fn edits_typed_after_the_question_arent_lost_to_its_answer(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor_saving("manual", cx);
    let mut other = app.open(HARBOR);
    switch_to(&mut other, "tooltip-clip");
    list_worktrees(&mut window);
    click_trash(&mut window, 2);

    type_in_merged(&mut other);
    window.click("confirm:Delete?");
    assert!(has(&app, MERGED, "").0);
    assert!(window.shows("toast:Couldn't delete worktree"));
}
