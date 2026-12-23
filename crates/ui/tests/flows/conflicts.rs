use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    Staging,
    fixtures::{CONFLICTED_SAMPLE, HARBOR, HARBOR_ROOT},
};

use crate::driver::{App, Key, Window};

/// The conflicted file that sorts first, with one conflict, and the one after, with two.
const OTHER: &str = "src/gui/layout.rs";

/// Harbor partway through a merge with conflicts in layout.rs and scale.rs, which show
/// `layout`, inline or in three panes, with layout.rs shown.
fn merging(layout: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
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
    let (_, mut window) = merging(layout, cx);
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
    let (app, mut window) = merging("panes", cx);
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
    let (mut app, mut window) = merging("panes", cx);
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

#[gpui::test]
fn a_conflicted_file_opened_from_the_files_panel_shows_its_conflicts_in_the_three_panes(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open(HARBOR);
    window.click("input:Filter files");
    window.type_text("layout.rs");
    window.click("row:layout.rs");
    assert!(window.shows_file("layout.rs"));
    assert!(window.shows("conflicts-left:1"));
}

#[gpui::test]
fn the_header_offers_the_modes_once_the_window_is_too_narrow_for_the_panes(
    cx: &mut TestAppContext,
) {
    let (_, mut window) = merging("panes", cx);
    let mut offers_modes_at = |width| {
        window.resize(width, 900.);
        window.wait(Duration::from_millis(100));
        window.shows("selected:Changes")
    };
    assert!(!offers_modes_at(1900.));
    assert!(offers_modes_at(900.));
    assert!(!offers_modes_at(1900.));
}
