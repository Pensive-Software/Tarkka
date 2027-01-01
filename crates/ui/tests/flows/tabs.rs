use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust,
    fixtures::{DOTFILES, DOTFILES_ROOT, FAKE_SERVER, FakeGit, TARKKA, TARKKA_ROOT, WORK_SETUP},
};

use crate::driver::{App, Key, Window};

/// The tarkka sample's uncommitted files, as their tabs name them, and a file no commit changed.
const FILES: [&str; 5] = ["palette.rs", "row.rs", "scope.rs", "colors.rs", "README.md"];
const PALETTE: &str = "crates/components/src/palette.rs";

fn tabs(window: &mut Window) -> Vec<&'static str> {
    let [tabs, _] = window.tab_rows(&FILES);
    tabs
}

fn open(window: &mut Window, file: &str) {
    window.open_in_editor(file);
}

/// The tarkka sample's Changes panel, with palette.rs open in the one tab.
fn changes(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "palette.rs");
    assert_eq!(tabs(&mut window), ["palette.rs"]);
    (app, window)
}

#[gpui::test]
fn selecting_a_file_thats_open_goes_to_its_tab(cx: &mut TestAppContext) {
    let (_, mut window) = changes(cx);
    open(&mut window, "row.rs");
    open(&mut window, "palette.rs");
    assert_eq!(tabs(&mut window), ["palette.rs", "row.rs"]);
    assert!(window.shows_file("palette.rs"));
}

#[gpui::test]
fn a_file_a_page_has_open_joins_its_language_server_in_a_tab(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_language_servers();
    let mut window = app.open(TARKKA);
    // Too short for the page to have root.rs on screen.
    window.resize(1200., 500.);
    window.click("rail:Changes");
    let root = "crates/ui/src/root.rs";
    assert_eq!(app.language_server(TARKKA_ROOT, root), None);

    open(&mut window, "root.rs");
    assert!(window.shows_file("root.rs"));
    let server = app.language_server(TARKKA_ROOT, root);
    assert_eq!(server.as_deref(), Some(FAKE_SERVER));
}

#[gpui::test]
fn a_definition_in_a_library_opens_only_to_read_and_apart_from_the_project(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx).with_language_servers();
    app.user_settings("editor.save = \"manual\"\n");
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        let text = b"Object first;\n";
        git.write_file(root, Path::new("First.java"), text).unwrap();
    });
    let mut window = app.open_editor(TARKKA, "First.java");
    window.follow_inside("editor:First.java", 80., 10.);
    assert!(window.shows_file("Object.java"));
    assert!(window.shows("tag:Not in the project"));

    window.type_text("mine");
    window.right_click("tab:Object.java");
    assert!(window.shows("menu-item:Close"));
    assert!(!window.shows("menu-item:Copy path"));
    window.press(Key::Dismiss);
    // Nothing of the project's is called that.
    window.press(Key::FilterFiles);
    window.type_text("Object.java");
    assert!(!window.shows("row:Object.java"));

    // Changes that are read again leave it open, and with nothing typed in it, it closes unasked.
    window.deactivate();
    window.activate();
    assert!(window.shows_file("Object.java"));
    window.middle_click("tab:Object.java");
    assert!(!window.shows("button:Save"));
    assert!(window.shows_file("First.java"));
    assert_eq!(app.file(TARKKA_ROOT, "First.java"), "Object first;\n");
    // The project's own file takes the typing, so closing it asks.
    window.click("content");
    window.type_text("mine");
    window.middle_click("tab:First.java");
    assert!(window.shows("button:Save"));
}

#[gpui::test]
fn a_tab_of_another_kind_shows_until_a_file_is_selected(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("terminal");
    assert!(window.shows("tab-shown:zsh"));
    assert!(!window.shows_file("palette.rs"));

    window.click("rail:Files");
    window.click("row:palette.rs");
    assert!(window.shows_file("palette.rs"));
    assert_eq!(window.tab_rows(&["palette.rs", "zsh"])[0].len(), 2);
}

#[gpui::test]
fn closing_the_last_tab_leaves_the_main_view_empty_until_a_file_is_selected(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = changes(cx);
    window.middle_click("tab:palette.rs");
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
    // Changes read again, as coming back to the window reads them, don't open it in its place.
    window.deactivate();
    window.activate();
    assert_eq!(tabs(&mut window), Vec::<&str>::new());

    open(&mut window, "row.rs");
    assert_eq!(tabs(&mut window), ["row.rs"]);
    assert!(window.shows_file("row.rs"));
}

#[gpui::test]
fn a_project_opens_with_nothing_shown_until_changes_is_picked(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    assert_eq!(tabs(&mut window), Vec::<&str>::new());

    window.click("rail:Changes");
    assert!(window.shows_page_at("palette.rs"));
}

#[gpui::test]
fn only_changes_on_the_rail_brings_back_the_changes_once_every_tab_is_closed(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = changes(cx);
    window.middle_click("tab:palette.rs");
    for panel in ["Pull requests", "Files"] {
        window.click(&format!("rail:{panel}"));
        assert_eq!(
            tabs(&mut window),
            Vec::<&str>::new(),
            "{panel} brought it back"
        );
    }
    window.click("rail:Changes");
    assert!(window.shows_page_at("palette.rs"));
}

/// The commit takes the staged row.rs and scope.rs. palette.rs keeps unstaged changes, and no
/// change of the sample's touches README.md.
#[gpui::test]
fn a_commit_closes_the_tabs_of_the_files_it_took(cx: &mut TestAppContext) {
    let (_, mut window) = changes(cx);
    for file in ["row.rs", "scope.rs", "colors.rs"] {
        open(&mut window, file);
    }
    open(&mut window, "README.md");
    window.click("input:Commit message");
    window.type_text("Commit from the view");
    window.press(Key::Commit);
    assert_eq!(tabs(&mut window), ["palette.rs", "colors.rs", "README.md"]);
}

/// The merge brought in Brewfile, and .zshrc has a change of its own.
#[gpui::test]
fn aborting_a_merge_closes_the_tabs_of_the_files_it_brought_in(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.merge(Path::new(DOTFILES_ROOT), Trust::Trusted, WORK_SETUP)
        .unwrap();
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    let files = [".zshrc", "Brewfile"];
    for file in files {
        open(&mut window, file);
    }
    assert_eq!(window.tab_rows(&files)[0], files);
    window.click("Abort");
    window.click("Abort");
    assert_eq!(window.tab_rows(&files)[0], [".zshrc"]);
}

#[gpui::test]
fn in_preview_the_next_file_takes_the_preview_tab_until_its_typed_in(cx: &mut TestAppContext) {
    let (mut app, mut window) = changes(cx);
    app.user_settings("editor.tabs = \"preview\"\n");
    open(&mut window, "row.rs");
    open(&mut window, "scope.rs");
    assert_eq!(tabs(&mut window), ["palette.rs", "scope.rs"]);

    window.click("content");
    window.type_text("// ");
    open(&mut window, "colors.rs");
    assert_eq!(tabs(&mut window), ["palette.rs", "scope.rs", "colors.rs"]);
}

#[gpui::test]
fn with_tabs_off_a_file_takes_the_place_of_the_one_shown(cx: &mut TestAppContext) {
    let (mut app, mut window) = changes(cx);
    app.user_settings("editor.tabs = \"off\"\n");
    open(&mut window, "row.rs");
    app.user_settings("editor.tabs = \"per_file\"\n");
    assert_eq!(tabs(&mut window), ["row.rs"]);
}

#[gpui::test]
fn the_tab_menu_closes_tabs_to_the_right_the_saved_ones_or_the_others(cx: &mut TestAppContext) {
    let (_, mut window) = typed_in("manual", cx);
    for file in ["row.rs", "scope.rs", "colors.rs"] {
        open(&mut window, file);
    }

    window.pick_in_menu("tab:scope.rs", "Close tabs to the right");
    assert_eq!(tabs(&mut window), ["palette.rs", "row.rs", "scope.rs"]);
    window.pick_in_menu("tab:row.rs", "Close saved tabs");
    assert_eq!(tabs(&mut window), ["palette.rs"]);
    open(&mut window, "colors.rs");
    window.pick_in_menu("tab:colors.rs", "Close others");
    window.click("button:Don't save");
    assert_eq!(tabs(&mut window), ["colors.rs"]);
}

/// palette.rs typed in under `save`, the user's setting for saving.
fn typed_in(save: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    app.user_settings(&format!("editor.save = \"{save}\"\n"));
    let mut window = app.open_editor(TARKKA, "palette.rs");
    window.click("content");
    window.type_text("TYPED");
    (app, window)
}

fn typed_on_disk(app: &App) -> bool {
    app.file(TARKKA_ROOT, PALETTE).contains("TYPED")
}

/// Closing palette.rs asks only while its edits aren't saved.
fn close_asks(window: &mut Window) -> bool {
    window.middle_click("tab:palette.rs");
    let asks = window.shows("confirm-warning");
    window.press(Key::Dismiss);
    asks
}

#[gpui::test]
fn under_manual_saving_save_saves_the_file_then_closes_its_tab(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", cx);
    window.middle_click("tab:palette.rs");
    assert!(window.shows("tab:palette.rs"), "it closed before asking");
    window.click("confirm-warning");
    assert!(typed_on_disk(&app));
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
}

#[gpui::test]
fn a_tab_whose_save_stops_stays_open_with_its_edits(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("manual", cx);
    // Someone else changed the file, so saving would overwrite them.
    app.outside_tarkka(|git| {
        let (root, file) = (Path::new(TARKKA_ROOT), Path::new(PALETTE));
        git.write_file(root, file, b"elsewhere").unwrap();
    });
    window.middle_click("tab:palette.rs");
    window.click("confirm-warning");
    assert_eq!(app.file(TARKKA_ROOT, PALETTE), "elsewhere");
    assert_eq!(tabs(&mut window), ["palette.rs"]);
    assert!(close_asks(&mut window), "the edits went");
}

#[gpui::test]
fn dont_save_throws_the_edits_away_and_closes_the_tab(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", cx);
    window.middle_click("tab:palette.rs");
    window.click("button:Don't save");
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
    assert!(!typed_on_disk(&app));
    open(&mut window, "palette.rs");
    assert!(!close_asks(&mut window), "the edits stayed");
}

/// Two windows on one worktree share a file's edits.
#[gpui::test]
fn dont_save_throws_the_edits_away_in_a_second_window_too(cx: &mut TestAppContext) {
    let (mut app, mut first) = typed_in("manual", cx);
    let mut second = app.open_editor(TARKKA, "palette.rs");
    assert!(second.shows_file("palette.rs"));
    first.activate();
    first.middle_click("tab:palette.rs");
    first.click("button:Don't save");

    // The second window's next save is what would write the thrown-away edits.
    app.user_settings("editor.save = \"auto\"\n");
    second.activate();
    second.click("content");
    second.type_text("MORE");
    second.deactivate();
    let file = app.file(TARKKA_ROOT, PALETTE);
    assert!(file.contains("MORE"), "the second window didn't save");
    assert!(
        !file.contains("TYPED"),
        "the second window kept the thrown-away edits"
    );
}

#[gpui::test]
fn cancel_or_escape_keeps_the_tab_and_its_edits(cx: &mut TestAppContext) {
    let (_, mut window) = typed_in("manual", cx);
    window.middle_click("tab:palette.rs");
    window.click("button:Cancel");
    assert!(!window.shows("confirm-warning"));
    window.middle_click("tab:palette.rs");
    window.press(Key::Dismiss);
    assert!(!window.shows("confirm-warning"));
    assert_eq!(tabs(&mut window), ["palette.rs"]);
    assert!(close_asks(&mut window), "the edits went");
}

#[gpui::test]
fn under_auto_saving_closing_saves_without_asking(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("auto", cx);
    window.middle_click("tab:palette.rs");
    assert!(!window.shows("confirm-warning"));
    assert_eq!(tabs(&mut window), Vec::<&str>::new());
    assert!(typed_on_disk(&app));
}

#[gpui::test]
fn a_tabs_file_opens_in_the_file_manager_until_its_deleted(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "README.md");
    window.pick_in_menu("tab:README.md", "Open in Finder");
    let readme = Path::new(TARKKA_ROOT).join("README.md");
    assert_eq!(window.in_file_manager(), Some(readme));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.delete_file(root, Trust::Trusted, Path::new("README.md"))
            .unwrap();
        git.commit(root, Trust::Trusted, "Delete the readme")
            .unwrap();
    });
    window.activate();
    window.right_click("tab:README.md");
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Open in Finder"));
}
