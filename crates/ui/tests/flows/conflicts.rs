use std::path::Path;

use gpui::TestAppContext;
use model::{
    LeftBy, Staging,
    fixtures::{FakeGit, HARBOR, HARBOR_ROOT},
};

use crate::driver::{App, Key, Window};

/// Harbor with conflicts that a stash left, one in layout.rs and two in scale.rs.
fn conflicted(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.leave_only_conflicts(Path::new(HARBOR_ROOT), LeftBy::Stash);
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(HARBOR);
    (app, window)
}

#[gpui::test]
fn a_conflicted_file_from_the_files_panel_is_read_in_place_and_resolved_on_the_screen(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = conflicted(cx);
    window.open_in_editor("scale.rs");
    assert!(window.shows_file("scale.rs"));
    assert!(!window.shows("leave-conflicts"));
    assert!(window.shows("conflicts-left:2 conflicts"));
    assert!(!window.shows("accept:answer-0-ours"));
    let sides = [
        "side-name:Ours morgan/ui-scaling",
        "side-name:Theirs your stash",
    ];
    assert!(sides.iter().all(|side| window.shows(side)));

    window.click("button:Resolve");
    assert!(window.shows("leave-conflicts"));
    assert!(window.shows("editor:scale.rs"));
    assert!(window.shows("accept:answer-0-ours"));
    assert!(sides.iter().all(|side| window.shows(side)));
}

#[gpui::test]
fn resolve_on_the_uncommitted_page_opens_the_screen_at_its_file(cx: &mut TestAppContext) {
    let (_, mut window) = conflicted(cx);
    // Both files have the button, and the click lands on the last one drawn.
    window.click("button:Resolve");
    assert!(window.shows("leave-conflicts"));
    assert!(window.shows("editor:scale.rs"));
}

#[gpui::test]
fn steps_go_round_the_conflicts_of_a_file_open_in_the_main_view(cx: &mut TestAppContext) {
    let (_, mut window) = conflicted(cx);
    window.open_in_editor("scale.rs");
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    for (step, line) in [
        (Key::NextConflict, 3),
        (Key::NextConflict, 14),
        (Key::NextConflict, 3),
        (Key::PreviousConflict, 14),
    ] {
        window.press(step);
        assert!(window.shows_file("scale.rs"));
        assert!(window.shows(&format!("caret-line:{line}")), "{line}");
    }
}

#[gpui::test]
fn staging_everything_skips_the_files_with_conflicts_and_says_so(cx: &mut TestAppContext) {
    let (app, mut window) = conflicted(cx);
    window.click("ring:stage-all");
    let changes = app.changes(HARBOR_ROOT);
    for file in &changes.uncommitted {
        let staged = file.staging() == Staging::Staged;
        assert_eq!(staged, !file.is_conflicted(), "{}", file.path.display());
    }
    assert_eq!(changes.conflicted_count(), 2);
    assert!(window.shows("notice-tooltip:Skipped 2 conflicted files"));
}
