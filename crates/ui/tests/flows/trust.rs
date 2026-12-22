use std::path::Path;

use gpui::TestAppContext;
use model::fixtures::{FakeGit, RefusedWrite, TARKKA, TARKKA_ROOT};

use crate::driver::{App, Area, Key, Window};

/// A window on the tarkka sample, which the user is asked to trust once the list of trusted
/// repositories arrives without it.
fn untrusted(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    let window = app.open(TARKKA);
    app.trust_none();
    (app, window)
}

#[gpui::test]
fn trust_repository_trusts_it_and_the_dialog_closes(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    assert!(window.shows("trust-repository"));
    window.click("trust-repository");
    assert!(!window.shows("trust-repository"));
    assert!(!window.shows("restricted"));
}

#[gpui::test]
fn an_untrusted_project_asks_with_the_keyboard_and_the_crumb_asks_again(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    assert!(window.shows("trust-repository"));
    assert!(
        window.focus_is_in(Area::TrustDialog),
        "typing would reach the project behind the dialog"
    );
    window.press(Key::Dismiss);
    assert!(!window.shows("trust-repository"));
    window.click("restricted");
    assert!(window.shows("trust-repository"));
}

#[gpui::test]
fn trust_on_the_run_page_asks_with_the_trust_dialog(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    window.press(Key::Dismiss);
    window.press(Key::OpenSettings);
    window.click("rail:Run");
    window.click("trust-project");
    assert!(window.shows("trust-repository"));
    // Only the dialog trusts it, so Not now leaves it restricted.
    window.press(Key::Dismiss);
    assert!(window.shows("restricted"));
}

#[gpui::test]
fn the_palette_waits_while_the_trust_dialog_asks(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    window.press(Key::OpenPalette);
    assert!(!window.shows("palette"));
    assert!(window.focus_is_in(Area::TrustDialog));
}

#[gpui::test]
async fn trust_that_cant_be_kept_keeps_asking(cx: &mut TestAppContext) {
    // Another repository where the sample was, on a mount Git can't write to.
    let git = FakeGit::default();
    git.replace(Path::new(TARKKA_ROOT));
    git.refuse_writes(Some(RefusedWrite::TrustKey));
    let mut app = App::on_git(git, cx);
    let mut window = app.open(TARKKA);
    // Reading it again finds no key.
    app.open_repository(TARKKA_ROOT).await;
    assert!(window.shows("trust-repository"));

    window.click("trust-repository");
    assert!(window.shows("trust-repository"));
    assert!(
        window.focus_is_in(Area::TrustDialog),
        "typing would reach the project behind the dialog"
    );
}

#[gpui::test]
fn run_asks_for_trust_after_not_now(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    window.press(Key::Dismiss);
    window.click("run");
    assert!(window.shows("trust-repository"));
    assert!(!window.shows("notice-tooltip:Running needs the desktop app"));
}

#[gpui::test]
fn changing_the_repository_asks_for_trust_after_not_now(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    let changes: [fn(&mut Window); 3] = [
        |window| window.click("ring:stage-all"),
        |window| window.click("Push"),
        |window| {
            window.press(Key::SwitchBranch);
            window.type_text("restricted");
            window.press(Key::CreateBranch);
        },
    ];
    for change in changes {
        window.press(Key::Dismiss);
        assert!(!window.shows("trust-repository"));
        window.click("rail:Changes");
        change(&mut window);
        assert!(window.shows("trust-repository"));
    }
}

#[gpui::test]
async fn changing_the_repository_before_its_trust_is_known_does_nothing(cx: &mut TestAppContext) {
    let mut app = App::before_trust_is_known(cx);
    let tarkka = app.open_repository(TARKKA_ROOT).await;
    let mut window = app.open(tarkka);
    let staged = app.changes(TARKKA_ROOT).staged_count();
    window.click("rail:Changes");
    window.click("ring:stage-all");
    assert_eq!(app.changes(TARKKA_ROOT).staged_count(), staged);
    assert!(!window.shows("toast"), "it failed and said so");
}

#[gpui::test]
fn not_now_lasts_across_worktrees_until_another_project_shows(cx: &mut TestAppContext) {
    let (_, mut window) = untrusted(cx);
    window.press(Key::Dismiss);
    window.press(Key::OpenPalette);
    window.type_text("palette-scopes");
    window.press(Key::Confirm);
    assert!(window.shows("branch:feat/palette-scopes"));
    assert!(!window.shows("trust-repository"));

    window.press(Key::OpenPalette);
    window.type_text("harbor");
    window.press(Key::Confirm);
    assert!(window.shows("project:harbor"));
    assert!(window.shows("trust-repository"));
}

#[gpui::test]
fn adding_a_worktree_asks_for_trust_and_goes_ahead_once_its_given(cx: &mut TestAppContext) {
    let (app, mut window) = untrusted(cx);
    let worktrees = |app: &App| app.repository(TARKKA_ROOT).worktrees.len();
    let before = worktrees(&app);
    window.press(Key::Dismiss);
    window.press(Key::OpenPalette);
    window.type_text("worktree:fix/new-thing");
    window.press(Key::CreateBranch);
    assert!(window.shows("trust-repository"));
    assert_eq!(worktrees(&app), before);
    window.click("trust-repository");
    assert_eq!(worktrees(&app), before + 1);
    assert!(window.shows("branch:fix/new-thing"));
}
