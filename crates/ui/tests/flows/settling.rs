use std::path::Path;

use gpui::{SharedString, TestAppContext};
use model::{
    Earlier, FileChange, GitBackend as _, LeftBy, Picked, Restore, Staging,
    Trust::Trusted,
    fixtures::{
        BranchCommit, CONFLICTED_SAMPLE, DOTFILES, DOTFILES_ROOT, FakeGit, HARBOR, HARBOR_ROOT,
        RefusedWrite,
    },
};

use crate::driver::{App, Key, Window};

const LAYOUT: &str = "src/gui/layout.rs";
const NOTES: &str = "notes.md";

/// Harbor with conflicts that a stash left, one in layout.rs and two in scale.rs, showing the
/// Changes panel.
fn popped(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.leave_only_conflicts(Path::new(HARBOR_ROOT), LeftBy::Stash);
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(HARBOR);
    (app, window)
}

/// Takes ours for every conflict, which leaves scale.rs showing.
fn settle_all(window: &mut Window) {
    window.click("in-progress-card:0 of 2 settled");
    for (file, conflicts) in [("layout.rs", 1), ("scale.rs", 2)] {
        window.click(&format!("row:{file}"));
        for nth in 0..conflicts {
            window.click(&format!("accept:answer-{nth}-ours"));
            window.click(&format!("dismiss:answer-{nth}-theirs"));
        }
    }
}

fn staging(app: &App, path: &str) -> Option<Staging> {
    let changes = app.changes(HARBOR_ROOT);
    changes.file(Path::new(path)).map(FileChange::staging)
}

#[gpui::test]
fn done_ends_a_stashs_conflicts_but_never_on_space(cx: &mut TestAppContext) {
    let (app, mut window) = popped(cx);
    assert!(!window.shows("Abort"), "Git has nothing to put back");
    let commits = app.changes(HARBOR_ROOT).commits.len();
    settle_all(&mut window);
    assert!(window.shows("next:Done"));
    assert!(!window.shows("confirm:Abort merge"));
    window.press(Key::StepForward);
    assert!(app.changes(HARBOR_ROOT).in_progress.is_some());

    let settled = app.changes(HARBOR_ROOT).uncommitted.len();
    window.press(Key::Commit);
    let changes = app.changes(HARBOR_ROOT);
    assert!(changes.in_progress.is_none());
    assert_eq!(changes.uncommitted.len(), settled);
    assert_eq!(changes.commits.len(), commits, "it made a commit");
    assert!(!window.shows("leave-conflicts"));
}

/// Dotfiles on the Changes panel, with a stash that conflicts with the newest commit, and an older
/// one. Returns their shas.
fn stashed(git: &FakeGit) -> [SharedString; 2] {
    let (root, notes) = (Path::new(DOTFILES_ROOT), Path::new(NOTES));
    let write = |text: &str| git.write_file(root, notes, text.as_bytes()).unwrap();
    let commit = |text: &str| {
        write(text);
        git.set_staged(root, Trusted, &[notes.into()], true)
            .unwrap();
        git.commit(root, Trusted, "Notes").unwrap();
    };
    commit("base\n");
    for stashed in ["older\n", "stashed\n"] {
        write(stashed);
        git.stash(root, Trusted, stashed).unwrap();
    }
    commit("committed\n");
    let changes = git.changes(root, Trusted, Earlier::up_to(0), None).unwrap();
    [0, 1].map(|at| changes.stashes[at].sha.clone())
}

fn stashes(app: &App) -> Vec<SharedString> {
    let stashes = app.changes(DOTFILES_ROOT).stashes;
    stashes.into_iter().map(|stash| stash.sha).collect()
}

#[gpui::test]
fn a_pop_that_conflicts_opens_the_screen_which_drops_or_keeps_the_stash(cx: &mut TestAppContext) {
    for (ending, keeps) in [("next:Done", false), ("button:Keep stash", true)] {
        let git = FakeGit::default();
        let [popped, older] = stashed(&git);
        let mut app = App::on_git(git, cx);
        let mut window = app.open_changes(DOTFILES);
        window.click("button:Pop");
        assert!(window.shows("leave-conflicts"), "the screen didn't open");
        assert!(!window.shows("button:Keep stash"), "a conflict is left");
        window.click("accept:answer-0-theirs");
        window.click("dismiss:answer-0-ours");
        window.click(ending);
        assert!(!window.shows("leave-conflicts"));
        assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
        assert_eq!(app.file(DOTFILES_ROOT, NOTES), "stashed\n");
        let left = match keeps {
            true => vec![popped, older],
            false => vec![older],
        };
        assert_eq!(stashes(&app), left);
    }
}

/// Tarkka can't tell a stash that was popped in a terminal, or before it last started, from one that
/// was applied to be kept.
#[gpui::test]
fn done_keeps_a_stash_that_was_brought_back_elsewhere(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let [popped, older] = stashed(&git);
    git.restore_stash(Path::new(DOTFILES_ROOT), Trusted, &popped, Restore::Pop)
        .unwrap();
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    assert!(!window.shows("button:Pop"), "Git would refuse another");
    window.click("in-progress-card:0 of 1 settled");
    window.click("accept:answer-0-theirs");
    window.click("dismiss:answer-0-ours");
    assert!(!window.shows("button:Keep stash"), "it's kept anyway");
    window.press(Key::Dismiss);
    assert!(!window.shows("button:Pop"), "it'd end these conflicts");
    window.click("in-progress-card:All settled");
    window.click("next:Done");
    assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
    assert_eq!(stashes(&app), [popped, older]);
    assert!(window.shows("button:Pop"));
}

/// The next commit undoes it, so Git's message for it is ready unless something else is typed.
#[gpui::test]
fn done_with_an_undone_commit_has_its_message_ready(cx: &mut TestAppContext) {
    let message = "Revert \"Round the scale\"\n\nThis reverts commit 4f1c2aa.";
    for (typed, committed) in [("", message), ("My own", "My own")] {
        let git = FakeGit::default();
        let undone = Picked {
            sha: "4f1c2aa".into(),
            message: message.into(),
        };
        git.leave_only_conflicts(Path::new(HARBOR_ROOT), LeftBy::Revert(undone));
        let mut app = App::on_git(git, cx);
        let mut window = app.open_changes(HARBOR);
        window.click("input:Commit message");
        window.type_text(typed);
        settle_all(&mut window);
        window.click("next:Done");
        assert!(app.changes(HARBOR_ROOT).in_progress.is_none());
        window.click("input:Commit message");
        window.press(Key::Commit);
        let title = committed.lines().next().unwrap();
        assert_eq!(app.changes(HARBOR_ROOT).commits[0].title, title);
    }
}

/// Commits the notes in the dotfiles, and then has another program copy two commits there, which
/// both conflict in them.
fn pick_two(git: &FakeGit) {
    let (root, notes) = (Path::new(DOTFILES_ROOT), Path::new(NOTES));
    git.write_file(root, notes, b"ours\n").unwrap();
    git.set_staged(root, Trusted, &[notes.into()], true)
        .unwrap();
    git.commit(root, Trusted, "Notes").unwrap();
    let commit = |message, text: &str| BranchCommit {
        message,
        files: vec![(NOTES, text.to_owned())],
    };
    let commits = vec![commit("One", "one\n"), commit("Two", "two\n")];
    git.cherry_pick(root, (NOTES, "base\n"), commits);
}

/// Dotfiles on the conflict screen, stopped on the first of two commits being copied there.
fn picking(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    pick_two(&git);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("in-progress-card:0 of 1 settled");
    (app, window)
}

fn newest_title(app: &App) -> SharedString {
    app.changes(DOTFILES_ROOT).commits[0].title.clone()
}

#[gpui::test]
fn a_settled_cherry_pick_is_committed_and_the_screen_goes_on_to_the_next(cx: &mut TestAppContext) {
    let (app, mut window) = picking(cx);
    assert!(!window.shows("confirm:Abort cherry-pick"));
    for title in ["One", "Two"] {
        assert_ne!(newest_title(&app), title);
        window.click("accept:answer-0-ours");
        window.click("accept:answer-0-theirs");
        window.click("next:Commit cherry-pick");
        assert_eq!(newest_title(&app), title);
    }
    assert!(!window.shows("leave-conflicts"));
    assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
}

#[gpui::test]
fn a_cherry_pick_that_settles_to_nothing_ends_without_a_commit(cx: &mut TestAppContext) {
    let (app, mut window) = picking(cx);
    window.press(Key::Dismiss);
    window.click("input:Commit message");
    window.press(Key::SelectAll);
    window.type_text("For One");
    window.click("in-progress-card:0 of 1 settled");
    for ends in ["next:Continue cherry-pick", "next:Done"] {
        window.click("accept:answer-0-ours");
        window.click("dismiss:answer-0-theirs");
        window.click(ends);
        assert!(!window.shows("commit-message:For One"));
    }
    assert!(!window.shows("leave-conflicts"));
    assert_eq!(newest_title(&app), "Notes");
    assert!(window.shows("commit-message:"));
}

/// Its commit takes every file it stopped on. What's typed for one commit isn't left for the next.
#[gpui::test]
fn a_cherry_pick_is_committed_from_the_changes_panel_with_what_is_typed(cx: &mut TestAppContext) {
    let (mut app, mut window) = picking(cx);
    window.click("accept:answer-0-theirs");
    window.click("dismiss:answer-0-ours");
    window.press(Key::Dismiss);
    window.click(&format!("ring:uncommitted-{NOTES}-ring"));
    assert!(window.shows("leave-conflicts"), "it was unstaged");
    window.press(Key::Dismiss);

    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Commit)));
    window.click("input:Commit message");
    window.press(Key::SelectAll);
    window.type_text("Typed");
    window.press(Key::Commit);
    assert_eq!(newest_title(&app), "Notes");
    assert!(window.shows("commit-message:Typed"));

    app.outside_tarkka(|git| git.refuse_writes(None));
    window.press(Key::Commit);
    assert_eq!(app.changes(DOTFILES_ROOT).commits[1].title, "Typed");
    assert_eq!(newest_title(&app), "Two");
    assert!(window.shows("commit-message:"));
}

/// It's for a commit of the user's own.
#[gpui::test]
fn a_cherry_pick_leaves_what_was_typed_before_it(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::default(), cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("input:Commit message");
    window.type_text("My own");
    app.outside_tarkka(pick_two);
    window.deactivate();
    window.activate();
    window.click("in-progress-card:0 of 1 settled");
    for title in ["One", "Two"] {
        window.click("accept:answer-0-ours");
        window.click("accept:answer-0-theirs");
        window.click("next:Commit cherry-pick");
        assert_eq!(newest_title(&app), title);
    }
    assert!(window.shows("commit-message:My own"));
}

/// Nothing was committed with it.
#[gpui::test]
fn a_cherry_pick_of_nothing_leaves_what_was_typed_before_it(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::default(), cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("input:Commit message");
    window.type_text("My own");
    app.outside_tarkka(pick_two);
    window.deactivate();
    window.activate();
    window.click("in-progress-card:0 of 1 settled");
    window.click("accept:answer-0-ours");
    window.click("dismiss:answer-0-theirs");
    window.press(Key::Dismiss);
    window.press(Key::Commit);
    window.press(Key::Dismiss);
    assert!(window.shows("in-progress-card:0 of 1 settled"));
    assert!(window.shows("commit-message:My own"));
}

/// Unlike a merge's, whose commit needs every file.
#[gpui::test]
fn a_settled_file_of_a_stash_can_be_left_out_of_a_commit(cx: &mut TestAppContext) {
    let (app, mut window) = popped(cx);
    settle_all(&mut window);
    window.press(Key::Dismiss);
    window.click(&format!("ring:uncommitted-{CONFLICTED_SAMPLE}-ring"));
    assert_eq!(staging(&app, CONFLICTED_SAMPLE), Some(Staging::Unstaged));

    // Typing more in it on the screen saves it, and leaves it out still.
    window.click("in-progress-card:All settled");
    window.click("row:scale.rs");
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.type_text("// Typed\n");
    window.deactivate();
    window.activate();
    assert!(
        app.file(HARBOR_ROOT, CONFLICTED_SAMPLE)
            .contains("// Typed")
    );
    assert_eq!(staging(&app, CONFLICTED_SAMPLE), Some(Staging::Unstaged));
    window.press(Key::Dismiss);
    window.press(Key::Dismiss);

    window.click("input:Commit message");
    window.type_text("Bring back the scale");
    window.press(Key::Commit);
    let changes = app.changes(HARBOR_ROOT);
    assert_eq!(changes.commits[0].title, "Bring back the scale");
    assert!(changes.in_progress.is_none());
    assert_eq!(staging(&app, LAYOUT), None);
    assert_eq!(staging(&app, CONFLICTED_SAMPLE), Some(Staging::Unstaged));
}
