use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust,
    fixtures::{DOTFILES, DOTFILES_ROOT, FakeGit, LAPTOP},
};

use crate::driver::{App, Area, Key, Window};

/// The dotfiles with laptop merging into main, stopped on two conflicts in .gitconfig, one in
/// .tmux.conf and a .wezterm.lua that laptop deleted, showing the Changes panel.
fn merging(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.merge(Path::new(DOTFILES_ROOT), Trust::Trusted, LAPTOP)
        .unwrap();
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(DOTFILES);
    (app, window)
}

/// The same, with the conflict screen open on `file`.
fn resolving(file: &str, cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = merging(cx);
    window.click(&format!("row:{file}"));
    assert!(window.shows(&format!("editor:{file}")));
    (app, window)
}

fn is_open(window: &mut Window) -> bool {
    window.shows("leave-conflicts")
}

/// Accepts both sides of the `nth` conflict of the file that shows.
fn accept_both(window: &mut Window, nth: usize) {
    window.click(&format!("accept:answer-{nth}-ours"));
    window.click(&format!("accept:answer-{nth}-theirs"));
}

#[gpui::test]
fn the_merge_card_opens_the_screen_and_esc_goes_back(cx: &mut TestAppContext) {
    let (_, mut window) = merging(cx);
    window.click("merge-card:0 of 3 settled");
    assert!(window.shows("editor:.gitconfig"));
    assert!(window.focus_is_in(Area::ConflictScreen));
    assert!(!window.shows("rail:Changes"), "the project still shows");

    window.press(Key::Dismiss);
    assert!(!is_open(&mut window));
    assert!(window.shows("merge-card:0 of 3 settled"));
    assert!(window.focus_is_in(Area::Project));
}

#[gpui::test]
fn a_file_the_merge_stopped_on_opens_the_screen_there(cx: &mut TestAppContext) {
    let (_, mut window) = resolving(".wezterm.lua", cx);
    assert!(is_open(&mut window));
    assert!(window.shows("conflict-file:Changed on main, deleted on laptop"));
}

#[gpui::test]
fn space_steps_through_every_conflict_and_shift_space_back(cx: &mut TestAppContext) {
    let (_, mut window) = resolving(".gitconfig", cx);
    let steps = [
        (".gitconfig", "next:Next conflict"),
        (".gitconfig", "next:Next: .tmux.conf"),
        (".tmux.conf", "next:Next: .wezterm.lua"),
        // None is answered, so the first comes round again.
        (".wezterm.lua", "next:Next: .gitconfig"),
    ];
    let at = |window: &mut Window, (file, next): (&str, &str)| {
        window.shows(&format!("editor:{file}")) && window.shows(next)
    };
    assert!(at(&mut window, steps[0]));
    for step in &steps[1..] {
        window.press(Key::StepForward);
        assert!(at(&mut window, *step), "{step:?}");
    }
    for step in steps[..3].iter().rev() {
        window.press(Key::StepBack);
        assert!(at(&mut window, *step), "back to {step:?}");
    }
}

#[gpui::test]
fn answers_are_there_to_come_back_to(cx: &mut TestAppContext) {
    let (_, mut window) = resolving(".gitconfig", cx);
    accept_both(&mut window, 0);
    assert!(window.shows("conflict-file:1 conflict"));
    window.press(Key::Dismiss);

    window.click("merge-card:0 of 3 settled");
    assert!(window.shows("conflict-file:1 conflict"));
    // It's at the one left, so answering that leaves none in the file.
    assert!(window.shows("next:Next: .tmux.conf"));
    accept_both(&mut window, 1);
    assert!(window.shows("conflict-file:No conflicts left"));
}

#[gpui::test]
fn a_space_in_the_result_is_typed_and_esc_stops_typing_before_it_leaves(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.type_text("# a b");
    assert!(window.shows("editor:.tmux.conf"), "the space stepped");

    window.press(Key::Dismiss);
    assert!(is_open(&mut window));
    window.press(Key::StepForward);
    assert!(window.shows("editor:.wezterm.lua"));
    window.press(Key::Dismiss);
    assert!(!is_open(&mut window));
    assert!(app.file(DOTFILES_ROOT, ".tmux.conf").starts_with("# a b"));
}

#[gpui::test]
fn the_palette_hands_the_keys_back_to_the_steps(cx: &mut TestAppContext) {
    let (_, mut window) = resolving(".tmux.conf", cx);
    window.press(Key::OpenPalette);
    window.press(Key::Dismiss);
    window.press(Key::StepForward);
    assert!(window.shows("editor:.wezterm.lua"));
}

#[gpui::test]
fn the_screen_goes_when_the_merge_ends_outside_tarkka(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".gitconfig", cx);
    window.deactivate();
    app.outside_tarkka(|git| {
        git.abort_merge(Path::new(DOTFILES_ROOT), Trust::Trusted)
            .unwrap()
    });
    window.activate();
    assert!(!is_open(&mut window));
    assert!(window.focus_is_in(Area::Project));
}
