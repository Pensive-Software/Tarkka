use std::path::Path;

use gpui::TestAppContext;
use model::{
    FileChange, Staging,
    fixtures::{CONFLICTED_SAMPLE, FakeGit, HARBOR, HARBOR_ROOT},
};

use crate::driver::{App, Key, Window};

const LAYOUT: &str = "src/gui/layout.rs";

/// Harbor with conflicts that a stash left, one in layout.rs and two in scale.rs, showing the
/// Changes panel.
fn popped(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.leave_only_conflicts(Path::new(HARBOR_ROOT));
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
