use std::path::Path;

use gpui::TestAppContext;
use model::{
    Changes, FileChange, GitBackend as _, Reconcile, Staging, Trust,
    fixtures::{BranchCommit, DOTFILES, DOTFILES_ROOT, FakeGit, WORK_SETUP, work_setup_commits},
};

use crate::driver::{App, Area, Key, Window};

/// The dotfiles on work-setup with `commits` that main lacks, showing the Changes panel.
fn diverged(commits: Vec<BranchCommit>, cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.diverge(Path::new(DOTFILES_ROOT), commits);
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(DOTFILES);
    (app, window)
}

/// Pulls to rebase, which stops on the first of the sample's three commits, in .gitconfig. The
/// third stops in .tmux.conf.
fn stopped(cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = diverged(work_setup_commits(), cx);
    rebase(&mut window, 3);
    assert!(at_commit(&mut window, 1, 3));
    (app, window)
}

fn rebase(window: &mut Window, commits: usize) {
    window.click("Pull");
    window.click(&format!("menu-item:Rebase {commits} commits onto main"));
}

/// Whether the screen shows, with the rebase stopped on the `nth` of `all` commits.
fn at_commit(window: &mut Window, nth: usize, all: usize) -> bool {
    window.shows("leave-conflicts")
        && window.shows(&format!("conflict-commits:Commit {nth} of {all}"))
}

/// Accepts both sides of the one conflict each of the sample's commits stops on.
fn settle(window: &mut Window) {
    window.click("accept:answer-0-ours");
    window.click("accept:answer-0-theirs");
}

fn titles(changes: &Changes) -> Vec<&str> {
    changes.commits.iter().map(|it| it.title.as_ref()).collect()
}

#[gpui::test]
fn a_pull_that_rebases_is_settled_commit_by_commit(cx: &mut TestAppContext) {
    let (app, mut window) = stopped(cx);
    assert!(window.shows("conflict-title:Rebasing work-setup onto main"));
    assert!(window.shows("editor:.gitconfig"));
    assert!(window.focus_is_in(Area::ConflictScreen));
    settle(&mut window);
    assert!(window.shows("next:Continue rebase"));
    window.press(Key::StepForward);
    assert!(at_commit(&mut window, 1, 3), "Space went on");

    window.press(Key::Commit);
    assert!(at_commit(&mut window, 3, 3));
    assert!(window.shows("editor:.tmux.conf"));
    assert!(window.shows("conflict-files:0 of 1 settled"));
    assert!(window.focus_is_in(Area::ConflictScreen));

    settle(&mut window);
    window.click("next:Finish rebase");
    let changes = app.changes(DOTFILES_ROOT);
    assert!(changes.in_progress.is_none() && changes.uncommitted.is_empty());
    let made = ["Keep more history", "Add git aliases", "Use the work email"];
    assert_eq!(titles(&changes), made);
    assert!(!window.shows("leave-conflicts"));
    assert!(window.shows("button:Rebased"));
    assert!(window.focus_is_in(Area::Project));
}

#[gpui::test]
fn a_second_window_says_rebased_once_its_done_and_not_when_it_stops(cx: &mut TestAppContext) {
    let (mut app, mut window) = diverged(work_setup_commits(), cx);
    let mut second = app.open_changes(DOTFILES);
    rebase(&mut window, 3);
    assert!(at_commit(&mut window, 1, 3));
    assert!(!second.shows("button:Pulled"));

    settle(&mut window);
    window.press(Key::Commit);
    assert!(at_commit(&mut window, 3, 3));
    assert!(!second.shows("button:Rebased"));

    settle(&mut window);
    window.press(Key::Commit);
    assert!(second.shows("button:Rebased"));
}

#[gpui::test]
fn the_commit_that_stopped_is_scrolled_to_in_a_short_window(cx: &mut TestAppContext) {
    let (_, mut window) = stopped(cx);
    window.resize(900., 300.);
    settle(&mut window);
    window.press(Key::Commit);
    assert!(at_commit(&mut window, 3, 3));
    let commit = window.bounds("conflict-commit:Keep more history");
    let files = window.bounds("conflict-files:0 of 1 settled");
    assert!(commit.bottom() <= files.top(), "it's under the files");
}

#[gpui::test]
fn undo_stops_at_the_commit_that_shows(cx: &mut TestAppContext) {
    let (app, mut window) = stopped(cx);
    settle(&mut window);
    window.press(Key::Commit);
    let first = app.file(DOTFILES_ROOT, ".gitconfig");
    settle(&mut window);
    for _ in 0..3 {
        window.press(Key::Undo);
    }
    assert!(at_commit(&mut window, 3, 3));
    assert!(window.shows("accept:answer-0-ours"));
    assert_eq!(app.file(DOTFILES_ROOT, ".gitconfig"), first);
}

/// Both commits change the same line, so the second stops in the file the first did.
#[gpui::test]
fn a_file_the_next_commit_stops_on_too_starts_afresh(cx: &mut TestAppContext) {
    let [mut first, second, _] = <[_; 3]>::try_from(work_setup_commits()).unwrap();
    first.files.truncate(1);
    let (path, text) = first.files[0].clone();
    let again = text.replace("sam@work", "sam@team");
    assert_ne!(again, text);
    let second = BranchCommit {
        files: vec![(path, again)],
        ..second
    };
    let (app, mut window) = diverged(vec![first, second], cx);
    window.open_in_editor(".gitconfig");
    window.click("rail:Changes");
    rebase(&mut window, 2);
    window.click("accept:answer-0-ours");
    window.click("dismiss:answer-0-theirs");
    window.press(Key::Commit);

    assert!(at_commit(&mut window, 2, 2));
    let stopped = app.file(DOTFILES_ROOT, ".gitconfig");
    assert!(stopped.contains("<<<<<<<") && stopped.contains("sam@team"));
    assert!(window.shows("conflict-file:1 conflict"));
    window.click("dismiss:answer-0-ours");
    window.click("accept:answer-0-theirs");
    let settled = app.file(DOTFILES_ROOT, ".gitconfig");
    assert!(settled.contains("sam@team") && !settled.contains("<<<<<<<"));
    window.click("next:Finish rebase");
    assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
}

#[gpui::test]
fn abort_warns_of_losing_the_commits_before_and_puts_the_branch_back(cx: &mut TestAppContext) {
    let (app, mut window) = stopped(cx);
    window.click("confirm:Abort rebase");
    assert!(window.shows("confirm:Abort rebase?"), "nothing is lost yet");
    window.press(Key::Dismiss);
    settle(&mut window);
    window.press(Key::Commit);
    assert!(at_commit(&mut window, 3, 3));

    window.click("confirm:Abort rebase");
    window.click("confirm:Abort and lose your answers?");
    let changes = app.changes(DOTFILES_ROOT);
    assert!(changes.in_progress.is_none());
    assert_eq!(titles(&changes).len(), 3);
    assert_eq!(app.branch(DOTFILES_ROOT).as_deref(), Some(WORK_SETUP));
    assert!(!window.shows("leave-conflicts"));
    assert!(window.shows("confirm:Aborted"));
}

#[gpui::test]
fn the_screen_follows_a_rebase_continued_outside_tarkka(cx: &mut TestAppContext) {
    let (mut app, mut window) = stopped(cx);
    window.click("accept:answer-0-ours");
    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(DOTFILES_ROOT);
        git.set_staged(root, Trust::Trusted, &[".gitconfig".into()], true)
            .unwrap();
        git.continue_rebase(root, Trust::Trusted).unwrap();
    });
    window.activate();
    assert!(at_commit(&mut window, 3, 3));
    assert!(window.shows("editor:.tmux.conf"));
    assert!(window.shows("conflict-file:1 conflict"));
}

/// Git won't write over a file that isn't tracked, and there's nothing to answer about it.
#[gpui::test]
fn a_commit_git_refuses_leaves_for_changes_and_says_why(cx: &mut TestAppContext) {
    let [first, _, last] = <[_; 3]>::try_from(work_setup_commits()).unwrap();
    let adds = BranchCommit {
        message: "Add notes",
        files: vec![("notes.md", "Notes\n".to_owned())],
    };
    let (mut app, mut window) = diverged(vec![first, adds, last], cx);
    rebase(&mut window, 3);
    settle(&mut window);
    let (root, notes) = (Path::new(DOTFILES_ROOT), Path::new("notes.md"));
    app.outside_tarkka(|git| git.write_file(root, notes, b"mine\n").unwrap());
    window.press(Key::Commit);
    assert!(!window.shows("leave-conflicts"));
    assert!(window.shows("notice-tooltip:Couldn't continue the rebase"));

    app.outside_tarkka(|git| {
        git.discard(root, Trust::Trusted, &[notes.into()], "Notes")
            .unwrap();
    });
    window.click("button:Continue rebase");
    assert!(at_commit(&mut window, 3, 3));
}

#[gpui::test]
fn a_file_the_commit_brought_in_stays_staged(cx: &mut TestAppContext) {
    let (app, mut window) = stopped(cx);
    window.press(Key::Dismiss);
    let staging = |file: &str| {
        let changes = app.changes(DOTFILES_ROOT);
        changes.file(Path::new(file)).unwrap().staging()
    };
    let brought_in = ".config/git/allowed_signers";
    window.click(&format!("ring:uncommitted-{brought_in}-ring"));
    assert_eq!(staging(brought_in), Staging::Staged);

    window.click("in-progress-card:0 of 1 settled");
    settle(&mut window);
    window.press(Key::Dismiss);
    window.click("ring:stage-all");
    assert_eq!(staging(brought_in), Staging::Staged);
    assert_eq!(staging(".gitconfig"), Staging::Staged);
}

/// The repository is opened again with the rebase left as it was.
#[gpui::test]
fn the_card_says_which_commit_and_opens_the_screen(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let root = Path::new(DOTFILES_ROOT);
    git.diverge(root, work_setup_commits());
    git.pull_with(root, Trust::Trusted, Reconcile::Rebase)
        .unwrap();
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    assert!(window.shows("in-progress-card-line:Commit 1 of 3"));
    window.click("in-progress-card:0 of 1 settled");
    assert!(at_commit(&mut window, 1, 3));
    let changes = app.changes(DOTFILES_ROOT);
    assert!(changes.uncommitted.iter().any(FileChange::is_conflicted));
}

/// Aborting then loses the commit that was settled since it asked.
#[gpui::test]
fn abort_asks_again_once_the_rebase_goes_on_outside_tarkka(cx: &mut TestAppContext) {
    let (mut app, mut window) = stopped(cx);
    window.press(Key::Dismiss);
    window.click("Abort");
    assert!(window.shows("confirm:Abort rebase?"));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(DOTFILES_ROOT);
        git.set_staged(root, Trust::Trusted, &[".gitconfig".into()], true)
            .unwrap();
        git.continue_rebase(root, Trust::Trusted).unwrap();
    });
    window.activate();
    assert_eq!(app.changes(DOTFILES_ROOT).rebasing().unwrap().step, 3);
    assert!(window.shows("Abort"));
    assert!(!window.shows("confirm:Abort rebase?"));
}

#[gpui::test]
fn abort_warns_of_no_answers_in_a_rebase_started_again_outside_tarkka(cx: &mut TestAppContext) {
    let (mut app, mut window) = stopped(cx);
    settle(&mut window);
    window.press(Key::Commit);
    assert!(at_commit(&mut window, 3, 3));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(DOTFILES_ROOT);
        git.abort_rebase(root, Trust::Trusted).unwrap();
        git.pull_with(root, Trust::Trusted, Reconcile::Rebase)
            .unwrap();
    });
    window.activate();
    assert!(at_commit(&mut window, 1, 3));
    window.click("confirm:Abort rebase");
    assert!(window.shows("confirm:Abort rebase?"));
}
