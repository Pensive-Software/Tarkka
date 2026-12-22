use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use model::{
    Changes, FileChange, GitBackend as _, Staging, Trust,
    fixtures::{FakeGit, RefusedWrite, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window};

const PALETTE: &str = "crates/components/src/palette.rs";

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

/// The title of tarkka's newest commit.
const NEWEST: &str = "feat: open the command palette with Ctrl K";

fn changes(app: &App) -> Changes {
    app.changes(TARKKA_ROOT)
}

type Ask = fn(&mut Window);
type Did = fn(&App) -> bool;

/// Ways to change the repository from the Changes panel, the palette and the keyboard, and
/// whether each was done.
const CHANGES: [(&str, Ask, Did); 8] = [
    (
        "stage all",
        |window| window.click("ring:stage-all"),
        |app| changes(app).staging() == Staging::Staged,
    ),
    (
        "push",
        |window| window.click("Push"),
        |app| changes(app).commits[0].pushed,
    ),
    (
        "commit",
        |window| {
            window.click("input:Commit message");
            window.type_text("Once trusted");
            window.press(Key::Commit);
        },
        |app| changes(app).commits[0].title == "Once trusted",
    ),
    (
        "undo commit",
        |window| window.pick_in_palette("undo last commit"),
        |app| changes(app).commits[0].title != NEWEST,
    ),
    (
        "stash",
        |window| {
            window.click("Stash");
            window.click("menu-item:Stash changes");
        },
        |app| !changes(app).stashes.is_empty(),
    ),
    (
        "discard one",
        |window| window.pick_in_menu("row:palette.rs", "Discard changes"),
        |app| changes(app).file(Path::new(PALETTE)).is_none(),
    ),
    (
        "discard all",
        |window| {
            window.click("Stash");
            window.click("menu-item:Discard all changes");
        },
        |app| changes(app).uncommitted.is_empty(),
    ),
    (
        "create a branch",
        |window| {
            window.press(Key::SwitchBranch);
            window.type_text("once-trusted");
            window.press(Key::CreateBranch);
        },
        |app| app.branch(TARKKA_ROOT).as_deref() == Some("once-trusted"),
    ),
];

/// The untrusted tarkka window with its Changes panel showing, after Not now.
fn not_now(cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = untrusted(cx);
    window.press(Key::Dismiss);
    window.click("rail:Changes");
    (app, window)
}

#[gpui::test]
fn what_asked_for_trust_is_done_once_its_given(cx: &mut TestAppContext) {
    for (name, ask, did) in CHANGES {
        let (app, mut window) = not_now(cx);
        ask(&mut window);
        assert!(window.shows("trust-repository"), "{name} didn't ask");
        assert!(!did(&app), "{name} didn't wait");
        window.click("trust-repository");
        assert!(did(&app), "{name} was forgotten");
        assert!(!window.shows("toast"), "{name} failed");
    }
}

#[gpui::test]
fn not_now_drops_what_asked_for_trust(cx: &mut TestAppContext) {
    let (app, mut window) = not_now(cx);
    window.click("ring:stage-all");
    window.press(Key::Dismiss);
    window.click("restricted");
    window.click("trust-repository");
    assert!(!window.shows("restricted"));
    assert_ne!(app.changes(TARKKA_ROOT).staging(), Staging::Staged);
}

#[gpui::test]
fn a_file_made_while_the_dialog_asks_is_staged_with_the_rest(cx: &mut TestAppContext) {
    let (mut app, mut window) = not_now(cx);
    window.click("ring:stage-all");
    app.outside_tarkka(|git| {
        git.create_file(Path::new(TARKKA_ROOT), Path::new("late.md"))
            .unwrap()
    });
    window.click("trust-repository");
    assert_eq!(app.changes(TARKKA_ROOT).staging(), Staging::Staged);
}

/// A click again would unstage it.
#[gpui::test]
fn a_file_staged_elsewhere_while_the_dialog_asks_stays_staged(cx: &mut TestAppContext) {
    let staging = |app: &App| {
        let changes = app.changes(TARKKA_ROOT);
        changes.file(Path::new(PALETTE)).map(FileChange::staging)
    };
    let (mut app, mut window) = not_now(cx);
    assert_ne!(staging(&app), Some(Staging::Staged));
    window.click(&format!("ring:uncommitted-{PALETTE}-ring"));
    app.outside_tarkka(|git| {
        let palette = [PathBuf::from(PALETTE)];
        git.set_staged(Path::new(TARKKA_ROOT), Trust::Trusted, &palette, true)
            .unwrap()
    });
    window.click("trust-repository");
    assert_eq!(staging(&app), Some(Staging::Staged));
}

#[gpui::test]
fn a_pushed_commit_warns_once_the_repository_is_trusted(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("Push");
    let commits = |app: &App| app.changes(TARKKA_ROOT).commits.len();
    let before = commits(&app);
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("rail:Files");
    window.pick_in_palette("undo last commit");
    assert!(!window.shows("confirm-warning"));

    window.click("trust-repository");
    assert!(window.shows("button:Undo anyway"));
    assert_eq!(commits(&app), before);
    window.click("confirm-warning");
    assert_eq!(commits(&app), before - 1);
}

/// Committing would add a commit under the title of the one being amended.
#[gpui::test]
fn an_amend_is_dropped_when_its_commit_isnt_the_newest_by_then(cx: &mut TestAppContext) {
    let (mut app, mut window) = not_now(cx);
    window.pick_in_menu(&format!("commit:{NEWEST}"), "Amend commit…");
    window.press(Key::Commit);
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.commit(root, Trust::Trusted, "Made elsewhere").unwrap();
        // So there's something to commit.
        git.set_staged(root, Trust::Trusted, &[PALETTE.into()], true)
            .unwrap()
    });
    window.click("trust-repository");
    assert_eq!(changes(&app).commits[0].title, "Made elsewhere");
}

#[gpui::test]
fn run_starts_once_the_repository_is_trusted(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_shell();
    let mut window = app.open(TARKKA);
    window.activate();
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("run");
    assert!(window.shows("trust-repository"));
    assert!(!window.shows("run-restart"));
    window.click("trust-repository");
    assert!(window.shows("run-restart"));
}

#[gpui::test]
fn run_is_dropped_when_another_command_took_its_place_by_then(cx: &mut TestAppContext) {
    let local = |name, command| format!("[[run]]\nname = \"{name}\"\ncommand = \"{command}\"\n");
    let pressed = local("docs", "echo docs");
    // The same name with another command, and a name that's gone, which leaves the first one.
    for since in [local("docs", "echo other"), local("other", "echo docs")] {
        let mut app = App::new(cx).with_shell();
        app.project_settings(TARKKA, &pressed);
        let mut window = app.open(TARKKA);
        window.activate();
        window.click("run-pick");
        window.click("run-config:docs");
        app.trust_none();
        window.press(Key::Dismiss);
        window.click("run");
        assert!(window.shows("trust-repository"));

        app.project_settings(TARKKA, &since);
        window.click("trust-repository");
        assert!(!window.shows("restricted"));
        // One going can be restarted, and one that ended has a log.
        let ran = window.shows("run-restart") || window.shows("run-log");
        assert!(!ran, "it ran {since}");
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
