//! Going back to what showed before with Ctrl Tab.

use std::{path::Path, sync::Arc, time::Duration};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust,
    fixtures::{
        DOTFILES, DOTFILES_ROOT, FakeForge, FakeGit, TARKKA, TARKKA_ROOT, WORK_SETUP,
        pull_requests::busy,
    },
};

use crate::driver::{App, Area, Key, Window};

/// palette.rs, then row.rs, then scope.rs, each opened in turn with `tabs` as the user's setting
/// for tabs.
fn three_files(tabs: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx).with_shell();
    app.user_settings(&format!("editor.tabs = \"{tabs}\"\n"));
    let mut window = app.open(TARKKA);
    window.activate();
    for file in ["palette.rs", "row.rs", "scope.rs"] {
        open(&mut window, file);
    }
    (app, window)
}

fn open(window: &mut Window, file: &str) {
    window.press(Key::FilterFiles);
    window.press(Key::SelectAll);
    window.type_text(file);
    window.click(&format!("row:{file}"));
}

fn edits(window: &mut Window, file: &str) -> bool {
    window.shows(&format!("editor:{file}"))
}

/// Leaves Tarkka for another app and returns, which reads the files again.
fn come_back(window: &mut Window) {
    window.deactivate();
    window.activate();
}

/// Ctrl Tab `times` times with Ctrl held, and then let go.
fn switch(window: &mut Window, times: usize) {
    for _ in 0..times {
        window.press(Key::NextView);
    }
    window.let_go();
}

#[gpui::test]
fn with_tabs_off_ctrl_tab_goes_back_to_the_file_shown_before(cx: &mut TestAppContext) {
    let (_, mut window) = three_files("off", cx);
    assert!(edits(&mut window, "scope.rs"));
    switch(&mut window, 1);
    assert!(edits(&mut window, "row.rs"));
    assert!(window.focus_is_in(Area::Editor));
    switch(&mut window, 1);
    assert!(
        edits(&mut window, "scope.rs"),
        "it didn't go back and forth"
    );
    switch(&mut window, 2);
    assert!(edits(&mut window, "palette.rs"));
}

#[gpui::test]
fn the_list_moves_while_ctrl_is_held_and_shows_nothing_else_until_its_let_go(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = three_files("off", cx);
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:row.rs"));
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:palette.rs"));
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:README.md"));
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:scope.rs"), "it didn't wrap");
    window.press(Key::PreviousView);
    window.press(Key::PreviousView);
    assert!(window.shows("recent-selected:palette.rs"));
    assert!(edits(&mut window, "scope.rs"));
    window.let_go();
    assert!(!window.shows("view-switcher"));
    assert!(edits(&mut window, "palette.rs"));
}

#[gpui::test]
fn escape_or_another_window_closes_the_list_and_stays(cx: &mut TestAppContext) {
    let (_, mut window) = three_files("off", cx);
    window.click("content");
    for cancel in [
        |window: &mut Window| window.press(Key::DismissHoldingCtrl),
        |window: &mut Window| {
            window.deactivate();
            window.activate();
        },
    ] {
        window.press(Key::NextView);
        assert!(window.shows("view-switcher"));
        cancel(&mut window);
        assert!(!window.shows("view-switcher"));
        window.let_go();
        assert!(edits(&mut window, "scope.rs"));
        assert!(window.focus_is_in(Area::Editor));
    }
}

#[gpui::test]
fn a_click_on_a_row_shows_it_and_one_outside_cancels(cx: &mut TestAppContext) {
    // macOS calls a click with Ctrl held a right click.
    for click in [Window::click, Window::right_click] {
        let (_, mut window) = three_files("off", cx);
        window.press(Key::NextView);
        click(&mut window, "recent:palette.rs");
        window.let_go();
        assert!(!window.shows("view-switcher"));
        assert!(edits(&mut window, "palette.rs"));

        window.press(Key::NextView);
        click(&mut window, "rail:Files");
        assert!(!window.shows("view-switcher"));
        window.let_go();
        assert!(edits(&mut window, "palette.rs"));
    }
}

#[gpui::test]
fn ctrl_shift_tab_opens_on_the_oldest(cx: &mut TestAppContext) {
    let (_, mut window) = three_files("off", cx);
    window.press(Key::PreviousView);
    assert!(window.shows("recent-selected:README.md"));
}

#[gpui::test]
fn in_preview_ctrl_tab_goes_back_to_files_whose_tab_was_taken(cx: &mut TestAppContext) {
    let (_, mut window) = three_files("preview", cx);
    assert!(!window.shows("tab:row.rs"));
    window.pick_in_palette(":5");
    switch(&mut window, 1);
    assert!(window.shows_file("row.rs"));
    assert!(!window.shows("tab:scope.rs"));
    switch(&mut window, 1);
    assert!(window.shows_file("scope.rs"));
}

#[gpui::test]
fn ctrl_tab_goes_to_a_file_in_the_other_half(cx: &mut TestAppContext) {
    let (_, mut window) = three_files("per_file", cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    window.click("quiet-content");
    assert!(window.shows_file("row.rs"));
    switch(&mut window, 1);
    assert!(window.shows_file("scope.rs"));
    assert!(window.shows("tab-quiet:row.rs"));
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn a_file_that_was_deleted_isnt_listed(cx: &mut TestAppContext) {
    let (mut app, mut window) = three_files("off", cx);
    let (root, file) = (Path::new(TARKKA_ROOT), "scratch.txt");
    app.outside_tarkka(|git| git.write_file(root, Path::new(file), b"Words\n").unwrap());
    come_back(&mut window);
    open(&mut window, file);
    open(&mut window, "row.rs");
    app.outside_tarkka(|git| git.lose_file(root, file));
    come_back(&mut window);
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:scope.rs"));
    assert!(!window.shows("recent:scratch.txt"));
}

#[gpui::test]
fn with_tabs_off_a_file_shows_where_it_was_left(cx: &mut TestAppContext) {
    let (app, mut window) = three_files("off", cx);
    window.pick_in_palette(":5");
    switch(&mut window, 1);
    switch(&mut window, 1);
    window.type_text("// left here");
    // Leaving the file saves it.
    switch(&mut window, 1);
    let text = app.file(TARKKA_ROOT, "crates/components/src/palette/scope.rs");
    let line = text.lines().nth(4).expect("it has more lines");
    assert!(line.contains("// left here"), "{text}");
}

#[gpui::test]
fn with_tabs_ctrl_tab_goes_by_what_showed_last_and_leaves_out_what_was_closed(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = three_files("per_file", cx);
    switch(&mut window, 2);
    assert!(window.shows_file("palette.rs"));
    window.middle_click("tab:scope.rs");
    window.press(Key::NextView);
    assert!(window.shows("recent-selected:row.rs"));
    assert!(!window.shows("recent:scope.rs"));
    window.let_go();
    assert!(window.shows_file("row.rs"));
}

#[gpui::test]
fn ctrl_tab_goes_to_a_terminal_and_back_out_of_it(cx: &mut TestAppContext) {
    let (app, mut window) = three_files("off", cx);
    window.click("terminal");
    assert!(window.focus_is_in(Area::Terminal));
    switch(&mut window, 1);
    assert!(edits(&mut window, "scope.rs"));
    switch(&mut window, 1);
    assert!(window.focus_is_in(Area::Terminal));
    window.type_text("typed");
    let screens = app.terminal_screens(TARKKA_ROOT);
    assert!(screens.concat().contains("typed"));
}

#[gpui::test]
fn ctrl_tab_goes_back_to_a_commits_page(cx: &mut TestAppContext) {
    let (app, mut window) = three_files("off", cx);
    let newest = app.changes(TARKKA_ROOT).commits[0].clone();
    window.click("rail:Changes");
    window.click(&format!("commit:{}", newest.title));
    open(&mut window, "row.rs");
    window.press(Key::NextView);
    assert!(window.shows(&format!("recent-selected:{}", newest.title)));
    window.let_go();
    assert!(!edits(&mut window, "row.rs"));
    switch(&mut window, 1);
    assert!(edits(&mut window, "row.rs"));
}

#[gpui::test]
fn ctrl_tab_goes_between_pull_requests_and_a_file(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_forge(Arc::new(FakeForge::default()));
    let mut window = app.open(TARKKA);
    window.activate();
    open(&mut window, "row.rs");
    window.click("rail:Pull requests");
    let pull = busy().open.into_iter().max_by_key(|pull| pull.updated);
    let pull = pull.expect("some are open");
    let listed = format!("pull:{}", pull.number);
    window.click(&listed);
    assert!(!window.shows(&listed));

    window.press(Key::NextView);
    assert!(window.shows("recent-selected:Pull requests"));
    window.press(Key::NextView);
    window.let_go();
    assert!(window.shows_file("row.rs"));
    assert!(window.shows("row:row.rs"), "the Files panel isn't back");

    window.press(Key::NextView);
    assert!(window.shows(&format!("recent-selected:{}", pull.title)));
    window.let_go();
    assert!(!edits(&mut window, "row.rs"));
    assert!(!window.shows(&listed), "the list shows instead");
    switch(&mut window, 2);
    assert!(window.shows(&listed));
}

#[gpui::test]
fn ctrl_tab_leaves_the_conflict_screen_and_comes_back_to_its_file(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.merge(Path::new(DOTFILES_ROOT), Trust::Trusted, WORK_SETUP)
        .unwrap();
    let mut window = App::on_git(git, cx).open_changes(DOTFILES);
    window.activate();
    open(&mut window, ".zshrc");
    window.click("rail:Changes");
    window.click("row:.tmux.conf");
    assert!(window.shows("leave-conflicts"));

    switch(&mut window, 1);
    assert!(!window.shows("leave-conflicts"));
    assert!(window.shows_file(".zshrc"));
    switch(&mut window, 1);
    assert!(window.shows("leave-conflicts"));
    assert!(edits(&mut window, ".tmux.conf"));
    assert!(window.focus_is_in(Area::ConflictScreen));
}

#[gpui::test]
fn with_tabs_off_a_markdown_file_shows_as_it_was_left(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("editor.tabs = \"off\"\n");
    app.outside_tarkka(|git| {
        let text = format!("![A ferry](ferry.png)\n\n{}", "Words\n\n".repeat(200));
        let root = Path::new(TARKKA_ROOT);
        git.write_file(root, Path::new("guide.md"), text.as_bytes())
            .unwrap();
    });
    let mut window = app.open(TARKKA);
    window.activate();
    open(&mut window, "guide.md");
    assert!(window.shows("markdown-page") && window.shows("image"));
    window.wait(Duration::from_secs(1));
    window.click("content");
    window.press(Key::PageEnd);
    assert!(!window.shows("image"));
    open(&mut window, "row.rs");
    switch(&mut window, 1);
    assert!(window.shows("markdown-page"));
    assert!(!window.shows("image"), "it went back to its start");

    // Left again before the file is read.
    switch(&mut window, 1);
    app.before_git_answers(|| {
        switch(&mut window, 1);
        switch(&mut window, 1);
    });
    assert!(edits(&mut window, "row.rs"));
    switch(&mut window, 1);
    assert!(window.shows("markdown-page"));
    assert!(!window.shows("image"), "it went back to its start");

    window.click("segment:Text");
    switch(&mut window, 1);
    assert!(edits(&mut window, "row.rs"));
    switch(&mut window, 1);
    assert!(edits(&mut window, "guide.md") && !window.shows("markdown-page"));
}

#[gpui::test]
fn a_markdown_file_left_side_by_side_shows_so_again_with_each_side_where_it_was(
    cx: &mut TestAppContext,
) {
    for tabs in ["off", "preview"] {
        let mut app = App::new(cx);
        app.user_settings(&format!("editor.tabs = \"{tabs}\"\n"));
        app.outside_tarkka(|git| {
            let text = format!("![A ferry](ferry.png)\n\n{}", "Words\n\n".repeat(200));
            let root = Path::new(TARKKA_ROOT);
            git.write_file(root, Path::new("guide.md"), text.as_bytes())
                .unwrap();
        });
        let mut window = app.open(TARKKA);
        window.activate();
        open(&mut window, "guide.md");
        window.click("segment:Side by side");
        window.pick_in_palette(":5");
        window.scroll("markdown-page", 300.);
        assert!(!window.shows("image"), "{tabs}");
        open(&mut window, "row.rs");
        assert!(!window.shows("markdown-page"), "{tabs}");

        switch(&mut window, 1);
        assert!(edits(&mut window, "guide.md"), "{tabs}");
        assert!(window.shows("markdown-page"), "{tabs}");
        assert!(!window.shows("image"), "{tabs}: the page is at its start");
        assert!(window.focus_is_in(Area::Editor), "{tabs}");
        window.type_text("left here");
        switch(&mut window, 1);
        let text = app.file(TARKKA_ROOT, "guide.md");
        assert_eq!(text.lines().nth(4), Some("left hereWords"), "{tabs}");
    }
}

#[gpui::test]
fn tabs_open_again_from_last_time_are_listed(cx: &mut TestAppContext) {
    let (mut app, window) = three_files("per_file", cx);
    drop(window);
    let mut window = app.open(TARKKA);
    window.activate();
    assert!(window.shows_file("scope.rs"));
    window.press(Key::NextView);
    assert!(window.shows("recent:palette.rs") || window.shows("recent-selected:palette.rs"));
    assert!(window.shows("recent:row.rs") || window.shows("recent-selected:row.rs"));
    window.let_go();
    assert!(!window.shows_file("scope.rs"));
}
