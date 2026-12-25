use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    FileChange, Staging,
    fixtures::{self, CONFLICTED_SAMPLE, FakeGit, HARBOR, HARBOR_ROOT, RefusedWrite},
};

use crate::driver::{App, Key, Window};

/// The conflicted file that sorts first, with one conflict, and the one after, with two.
const OTHER: &str = "src/gui/layout.rs";

/// Harbor stopped partway through a rebase on conflicts in layout.rs and scale.rs, which show
/// `layout`, inline or in three panes, with layout.rs shown in the editor.
fn rebasing(layout: &str, cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
    let mut app = App::on_git(git, cx);
    app.user_settings(&format!("editor.conflict_layout = \"{layout}\"\n"));
    let mut window = app.open_changes(HARBOR);
    window.click("row:layout.rs");
    (app, window)
}

/// Puts the cursor at the start of `line`, counting from 1, which takes the keyboard to the
/// editor.
fn go_to_line(window: &mut Window, line: usize) {
    window.press(Key::GoToLine);
    window.type_text(&line.to_string());
    window.press(Key::Confirm);
}

/// Whether `file` shows with `left` conflicts, and the cursor on `line`, counting from 1.
fn at(window: &mut Window, file: &str, left: usize, line: usize) -> bool {
    window.shows_file(file)
        && window.shows(&format!("conflicts-left:{left}"))
        && window.shows(&format!("caret-line:{line}"))
}

/// Steps forward from the top of layout.rs through both conflicted files and round to the first,
/// then back. `lines` are where the cursor lands for layout.rs's conflict and scale.rs's two.
fn steps_through_both_files(
    layout: &str,
    [only, first, second]: [usize; 3],
    cx: &mut TestAppContext,
) {
    let (_, mut window) = rebasing(layout, cx);
    go_to_line(&mut window, 1);
    window.press(Key::NextConflict);
    assert!(at(&mut window, "layout.rs", 1, only));
    window.press(Key::NextConflict);
    assert!(at(&mut window, "scale.rs", 2, first));
    window.press(Key::NextConflict);
    assert!(at(&mut window, "scale.rs", 2, second));
    // Past the last conflicted file is the first again.
    window.press(Key::NextConflict);
    assert!(at(&mut window, "layout.rs", 1, only));
    // Stepping back lands on the last conflict of the file before.
    window.press(Key::PreviousConflict);
    assert!(at(&mut window, "scale.rs", 2, second));
    window.press(Key::PreviousConflict);
    assert!(at(&mut window, "scale.rs", 2, first));
}

#[gpui::test]
fn steps_go_through_a_files_conflicts_and_on_to_the_next_conflicted_file(cx: &mut TestAppContext) {
    // Inline, the cursor lands in the conflict, under its first marker line.
    steps_through_both_files("inline", [3, 3, 14], cx);
}

#[gpui::test]
fn steps_in_the_three_panes_land_past_each_conflict(cx: &mut TestAppContext) {
    // The result shows a band in place of a conflict's lines, so the cursor lands on the line
    // after it.
    steps_through_both_files("panes", [7, 7, 19], cx);
}

#[gpui::test]
fn the_cursor_and_edits_stay_out_of_a_conflict_in_the_three_panes(cx: &mut TestAppContext) {
    let (app, mut window) = rebasing("panes", cx);
    let conflicted = app.file(HARBOR_ROOT, OTHER);
    go_to_line(&mut window, 1);
    window.press(Key::NextConflict);
    // The cursor lands past the band. Backspace there would join that line onto the conflict's
    // last marker.
    assert!(window.shows("caret-line:7"));
    window.press(Key::Backspace);
    // Left steps over every line of the conflict, to the end of the line before it.
    window.press(Key::Left);
    assert!(window.shows("caret-line:1"));
    window.press(Key::Delete);
    window.press(Key::Right);
    assert!(window.shows("caret-line:7"));
    // Leaving the window saves any edit.
    window.deactivate();
    assert_eq!(app.file(HARBOR_ROOT, OTHER), conflicted);
}

#[gpui::test]
fn marking_a_file_resolved_saves_its_edits_and_stages_it(cx: &mut TestAppContext) {
    let (mut app, mut window) = rebasing("panes", cx);
    // Saving by hand, so it's Mark resolved that saves.
    app.user_settings("editor.save = \"manual\"\n");
    let settled = "pub fn row_height(metrics: &Metrics) -> f32 {\n    metrics.row_height\n}\n";
    go_to_line(&mut window, 1);
    window.press(Key::SelectAll);
    window.type_text(settled);
    assert!(!window.shows("conflicts-left:1"));

    window.click("button:Mark resolved");
    assert_eq!(app.file(HARBOR_ROOT, OTHER), settled);
    let changes = app.changes(HARBOR_ROOT);
    let file = changes.file(Path::new(OTHER)).unwrap();
    assert!(!file.is_conflicted());
    assert_eq!(file.staging(), Staging::Staged);
    assert_eq!(changes.conflicted_count(), 1);
    assert!(
        changes
            .file(Path::new(CONFLICTED_SAMPLE))
            .unwrap()
            .is_conflicted()
    );
}

/// Opens layout.rs from the Files panel, which shows it in Plain mode.
fn open_from_files(window: &mut Window) {
    window.click("input:Filter files");
    window.type_text("layout.rs");
    window.click("row:layout.rs");
    assert!(window.shows_file("layout.rs"));
}

fn is_conflicted(app: &App, path: &str) -> bool {
    let changes = app.changes(HARBOR_ROOT);
    let file = changes.file(Path::new(path));
    file.is_some_and(FileChange::is_conflicted)
}

#[gpui::test]
fn a_conflicted_file_opened_from_the_files_panel_shows_its_conflicts_in_the_three_panes(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open(HARBOR);
    open_from_files(&mut window);
    assert!(window.shows("conflicts-left:1"));
}

#[gpui::test]
fn a_file_in_plain_mode_inline_counts_its_conflicts_and_steps_through_them(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx);
    app.user_settings("editor.conflict_layout = \"inline\"\n");
    let mut window = app.open(HARBOR);
    open_from_files(&mut window);
    assert!(!window.shows("button:Mark resolved"));
    go_to_line(&mut window, 1);
    window.press(Key::NextConflict);
    // The marker lines show as text here, so the cursor lands on the first one.
    assert!(at(&mut window, "layout.rs", 1, 2));
}

#[gpui::test]
fn a_file_in_plain_mode_too_narrow_for_the_panes_counts_its_conflicts(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(HARBOR);
    window.resize(900., 700.);
    open_from_files(&mut window);
    window.wait(Duration::from_millis(100));
    assert!(window.shows("selected:Plain"), "the panes show");
    assert!(window.shows("conflicts-left:1"));
    assert!(!window.shows("button:Mark resolved"));
}

/// Replaces all of the shown file's text.
fn retype(window: &mut Window, text: &str) {
    go_to_line(window, 1);
    window.press(Key::SelectAll);
    window.type_text(text);
}

#[gpui::test]
fn a_marker_left_behind_is_stepped_to_and_asked_about_before_its_file_is_resolved(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = rebasing("inline", cx);
    retype(&mut window, "fn a() {}\n>>>>>>> master\nfn b() {}\n");
    assert!(window.shows("markers-left:1"));
    go_to_line(&mut window, 1);
    window.press(Key::NextConflict);
    assert!(window.shows_file("layout.rs"));
    assert!(window.shows("caret-line:2"));

    window.click("confirm:Mark resolved");
    window.press(Key::Dismiss);
    window.click("confirm:Mark resolved");
    assert!(is_conflicted(&app, OTHER));
    window.click("confirm:Mark resolved anyway?");
    assert!(!is_conflicted(&app, OTHER));
}

/// Marks layout.rs resolved with a save that fails, then saves it with `text`.
fn save_after_a_failed_resolve(text: &str, cx: &mut TestAppContext) {
    let (mut app, mut window) = rebasing("inline", cx);
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
    retype(&mut window, "fn row_height() {}\n");
    window.click("button:Mark resolved");
    assert!(is_conflicted(&app, OTHER), "the save didn't fail");

    app.outside_tarkka(|git| git.refuse_writes(None));
    retype(&mut window, text);
    window.deactivate();
    assert!(app.file(HARBOR_ROOT, OTHER).contains(">>>>>>>"));
    assert!(is_conflicted(&app, OTHER));
}

#[gpui::test]
fn a_file_whose_conflicts_came_back_after_its_save_failed_stays_conflicted(
    cx: &mut TestAppContext,
) {
    save_after_a_failed_resolve("<<<<<<<\n=======\n>>>>>>>", cx);
}

#[gpui::test]
fn a_file_that_got_a_marker_after_its_save_failed_stays_conflicted(cx: &mut TestAppContext) {
    save_after_a_failed_resolve(">>>>>>> master", cx);
}

/// Clicks the ring that stages the file at `path`.
fn click_ring(window: &mut Window, path: &str) {
    window.click(&format!("ring:uncommitted-{path}-ring"));
}

#[gpui::test]
fn staging_a_file_with_conflicts_from_the_panel_opens_it_at_the_first_one(cx: &mut TestAppContext) {
    let (app, mut window) = rebasing("inline", cx);
    window.click("row:scale.rs");
    go_to_line(&mut window, 19);
    click_ring(&mut window, CONFLICTED_SAMPLE);
    // From the last line, a step would leave the file. From its first conflict, it's to the second.
    window.click("icon-button:Next conflict (F7)");
    assert!(window.shows_file("scale.rs"));
    click_ring(&mut window, OTHER);
    assert!(window.shows_file("layout.rs"));
    assert!(is_conflicted(&app, CONFLICTED_SAMPLE) && is_conflicted(&app, OTHER));
}

#[gpui::test]
fn staging_a_file_from_the_panel_waits_for_its_last_marker_to_go(cx: &mut TestAppContext) {
    let (app, mut window) = rebasing("inline", cx);
    let mut stage_with = |text| {
        retype(&mut window, text);
        // Leaving the window saves the file.
        window.deactivate();
        window.activate();
        click_ring(&mut window, OTHER);
        !is_conflicted(&app, OTHER)
    };
    assert!(!stage_with("fn a() {}\n>>>>>>> master\n"));
    assert!(stage_with("fn a() {}\n"));
}

#[gpui::test]
fn staging_everything_skips_the_files_with_conflicts_and_says_so(cx: &mut TestAppContext) {
    let (app, mut window) = rebasing("inline", cx);
    window.click("ring:stage-all");
    let changes = app.changes(HARBOR_ROOT);
    for file in &changes.uncommitted {
        let staged = file.staging() == Staging::Staged;
        assert_eq!(staged, !file.is_conflicted(), "{}", file.path.display());
    }
    assert_eq!(changes.conflicted_count(), 2);
    assert!(window.shows("notice-tooltip:Skipped 2 conflicted files"));
}

#[gpui::test]
fn the_header_offers_the_modes_once_the_window_is_too_narrow_for_the_panes(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = rebasing("panes", cx);
    let mut offers_modes_at = |width| {
        window.resize(width, 900.);
        window.wait(Duration::from_millis(100));
        window.shows("selected:Changes")
    };
    assert!(!offers_modes_at(1900.));
    assert!(offers_modes_at(900.));
    assert!(!offers_modes_at(1900.));
}
