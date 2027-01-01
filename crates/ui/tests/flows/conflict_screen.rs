use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    FileChange, GitBackend as _, Staging, Trust, Version,
    fixtures::{
        DOTFILES, DOTFILES_ROOT, FakeGit, Incoming, RefusedWrite, WORK_SETUP, icon, in_folders,
    },
};

use crate::driver::{App, Area, Key, Window};

/// The files merging work-setup stops on.
const STOPPED_ON: [&str; 3] = [".gitconfig", ".tmux.conf", ".wezterm.lua"];

/// The dotfiles with work-setup merging into main, stopped on two conflicts in .gitconfig, one in
/// .tmux.conf and a .wezterm.lua that work-setup deleted, showing the Changes panel.
fn merging(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.merge(Path::new(DOTFILES_ROOT), Trust::Trusted, WORK_SETUP)
        .unwrap();
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(DOTFILES);
    (app, window)
}

/// [`merging`], with the conflict screen open on `file`.
fn resolving(file: &str, cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = merging(cx);
    window.click(&format!("row:{file}"));
    assert!(window.shows(&format!("editor:{file}")));
    (app, window)
}

/// The conflict screen when the merge stops on `more` too, showing `file`.
fn resolving_more(more: Vec<Incoming>, file: &str, cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    let root = Path::new(DOTFILES_ROOT);
    git.bring_in(root, more);
    git.merge(root, Trust::Trusted, WORK_SETUP).unwrap();
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.click(&format!("row:{file}"));
    (app, window)
}

/// The conflict screen when the merge stops on a picture too, which it shows.
fn resolving_icon(cx: &mut TestAppContext) -> (App, Window) {
    resolving_more(vec![icon()], "icon.png", cx)
}

fn icon_on_disk(app: &App) -> Version {
    app.version(DOTFILES_ROOT, "icon.png")
}

fn is_open(window: &mut Window) -> bool {
    window.shows("leave-conflicts")
}

/// Accepts both sides of the `nth` conflict of the file that shows.
fn accept_both(window: &mut Window, nth: usize) {
    window.click(&format!("accept:answer-{nth}-ours"));
    window.click(&format!("accept:answer-{nth}-theirs"));
}

fn is_conflicted(app: &App, file: &str) -> bool {
    let changes = app.changes(DOTFILES_ROOT);
    let file = changes.file(Path::new(file));
    file.is_some_and(FileChange::is_conflicted)
}

/// Settles all three files, which leaves the last of them showing.
fn settle_all(window: &mut Window) {
    window.click("row:.gitconfig");
    accept_both(window, 0);
    accept_both(window, 1);
    window.click("row:.tmux.conf");
    accept_both(window, 0);
    window.click("row:.wezterm.lua");
    window.click("accept:answer-0-theirs");
}

/// Whether the merge ended with every file it stopped on in its commit.
fn is_committed(app: &App) -> bool {
    let changes = app.changes(DOTFILES_ROOT);
    let left = |file| changes.file(Path::new(file)).is_some();
    changes.in_progress.is_none() && !STOPPED_ON.into_iter().any(left)
}

/// Types `text` at the top of the result.
fn type_in_result(window: &mut Window, text: &str) {
    type_on_line(window, 1, text);
}

fn type_on_line(window: &mut Window, line: usize, text: &str) {
    window.press(Key::GoToLine);
    window.type_text(&line.to_string());
    window.press(Key::Confirm);
    window.type_text(text);
}

/// The line each conflict of `file` starts on, counted from 1.
fn conflicts_in(app: &App, file: &str) -> Vec<usize> {
    let text = app.file(DOTFILES_ROOT, file);
    let lines = text.lines().enumerate();
    lines
        .filter(|(_, line)| line.starts_with("<<<<<<<"))
        .map(|(nth, _)| nth + 1)
        .collect()
}

/// Writes `text` to `file` and comes back to Tarkka, as saving it in another editor does.
fn write_outside(app: &mut App, window: &mut Window, file: &str, text: &str) {
    window.deactivate();
    app.outside_tarkka(|git| {
        git.write_file(Path::new(DOTFILES_ROOT), Path::new(file), text.as_bytes())
            .unwrap();
    });
    window.activate();
}

/// Stages `file` and comes back to Tarkka, as `git add` in a terminal does.
fn settle_outside(app: &mut App, window: &mut Window, file: &str) {
    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(DOTFILES_ROOT);
        git.set_staged(root, Trust::Trusted, &[file.into()], true)
            .unwrap();
    });
    window.activate();
}

fn click_ring(window: &mut Window, file: &str) {
    window.click(&format!("ring:uncommitted-{file}-ring"));
}

#[gpui::test]
fn the_merge_card_opens_the_screen_and_esc_goes_back(cx: &mut TestAppContext) {
    let (_, mut window) = merging(cx);
    window.click("in-progress-card:0 of 3 settled");
    assert!(window.shows("editor:.gitconfig"));
    assert!(window.focus_is_in(Area::ConflictScreen));
    assert!(!window.shows("rail:Changes"), "the project still shows");

    window.press(Key::Dismiss);
    assert!(!is_open(&mut window));
    assert!(window.shows("in-progress-card:0 of 3 settled"));
    assert!(window.focus_is_in(Area::Project));

    // The title has a tooltip, which leaves the click to the card.
    window.click("in-progress-title");
    assert!(is_open(&mut window));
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

    window.click("in-progress-card:0 of 3 settled");
    assert!(window.shows("conflict-file:1 conflict"));
    // It's at the one left, so answering that leaves none in the file.
    assert!(window.shows("next:Next: .tmux.conf"));
    accept_both(&mut window, 1);
    assert!(window.shows("conflict-file:Settled"));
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
fn a_conflict_with_both_sides_dismissed_leaves_whats_typed_in_its_result(cx: &mut TestAppContext) {
    dismissing_both_leaves_whats_typed(1920., cx);
}

#[gpui::test]
fn a_conflict_in_a_narrow_window_has_a_line_to_type_on_too(cx: &mut TestAppContext) {
    dismissing_both_leaves_whats_typed(900., cx);
}

fn dismissing_both_leaves_whats_typed(width: f32, cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    window.resize(width, 700.);
    let line = conflicts_in(&app, ".tmux.conf")[0];
    type_on_line(&mut window, line, "set -g status off");
    assert!(
        window.shows("conflict-file:1 conflict"),
        "typing settled it"
    );

    window.click("dismiss:answer-0-ours");
    window.click("dismiss:answer-0-theirs");
    assert!(window.shows("conflict-file:Settled"));
    let settled = app.file(DOTFILES_ROOT, ".tmux.conf");
    assert_eq!(settled.lines().nth(line - 1), Some("set -g status off"));
    assert!(!is_conflicted(&app, ".tmux.conf"));
}

#[gpui::test]
fn the_steps_go_on_from_the_result_last_typed_in(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".gitconfig", cx);
    let second = conflicts_in(&app, ".gitconfig")[1];
    assert!(window.shows("next:Next conflict"));
    type_on_line(&mut window, second, "x");
    window.press(Key::Dismiss);
    window.press(Key::StepForward);
    assert!(window.shows("editor:.tmux.conf"));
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

#[gpui::test]
fn a_files_last_answer_saves_and_stages_it(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".gitconfig", cx);
    // Nothing else saves it.
    app.user_settings("editor.save = \"manual\"\n");
    accept_both(&mut window, 0);
    window.click("dismiss:answer-1-ours");
    assert!(is_conflicted(&app, ".gitconfig"));
    window.click("accept:answer-1-theirs");

    assert!(!is_conflicted(&app, ".gitconfig"));
    assert!(window.shows("conflict-file:Settled"));
    assert!(window.shows("conflict-files:1 of 3 settled"));
    let text = app.file(DOTFILES_ROOT, ".gitconfig");
    assert!(text.contains("ff = only") && !text.contains("rebase = true"));
    assert!(!text.contains("<<<<<<<"));
}

#[gpui::test]
fn the_folders_open_down_to_the_file_the_steps_go_to(cx: &mut TestAppContext) {
    let (_, mut window) = resolving_more(in_folders(), ".wezterm.lua", cx);
    window.click("segment:Tree");
    window.resize(1000., 200.);
    assert!(!window.shows("row:keys.lua"));
    window.press(Key::StepForward);
    assert!(window.shows("row-selected:init.lua"));
    assert!(!window.shows("row:.wezterm.lua"));
    for _ in 0..2 {
        window.press(Key::StepForward);
    }
    let (row, list) = (
        window.bounds("row-selected:keys.lua"),
        window.bounds("conflict-file-rows"),
    );
    assert!(row.top() >= list.top() && row.bottom() <= list.bottom());
}

#[gpui::test]
fn taking_an_answer_back_leaves_its_file_conflicted_again(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    let conflicted = app.file(DOTFILES_ROOT, ".tmux.conf");
    accept_both(&mut window, 0);
    assert!(!is_conflicted(&app, ".tmux.conf"));
    window.click("undo:answer-0-ours");
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), conflicted);

    window.click("accept:answer-0-ours");
    assert!(!is_conflicted(&app, ".tmux.conf"));
}

#[gpui::test]
fn clicking_an_answer_twice_never_takes_it_back(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    for side in ["ours", "theirs"] {
        for answer in ["accept", "dismiss"] {
            let at = window.bounds(&format!("{answer}:answer-0-{side}")).center();
            for _ in 0..2 {
                window.click_at_pixels(at.x.into(), at.y.into());
            }
            window.click(&format!("undo:answer-0-{side}"));
        }
    }

    // Accepting a side here dismisses the other, whose X is where it was.
    window.click("row:.wezterm.lua");
    let dismiss = window.bounds("dismiss:answer-0-theirs").center();
    window.click("accept:answer-0-ours");
    window.click_at_pixels(dismiss.x.into(), dismiss.y.into());
    assert!(!is_conflicted(&app, ".wezterm.lua"));
}

#[gpui::test]
fn a_double_click_on_undo_gives_no_answer(cx: &mut TestAppContext) {
    let (_, mut window) = resolving(".tmux.conf", cx);
    for side in ["ours", "theirs"] {
        for answer in ["accept", "dismiss"] {
            window.click(&format!("{answer}:answer-0-{side}"));
            window.double_click(&format!("undo:answer-0-{side}"));
            assert!(window.shows(&format!("accept:answer-0-{side}")));
        }
    }
}

#[gpui::test]
fn undo_takes_back_the_last_answer_from_whichever_file_shows(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".gitconfig", cx);
    window.click("accept:answer-0-ours");
    window.click("row:.tmux.conf");
    accept_both(&mut window, 0);
    window.press(Key::StepForward);
    assert!(window.shows("editor:.wezterm.lua"));

    window.press(Key::Undo);
    assert!(window.shows("editor:.tmux.conf"));
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("undo:answer-0-ours"), "it took back both");
    window.press(Key::Undo);
    window.press(Key::Undo);
    assert!(window.shows("editor:.gitconfig"));
    assert!(window.shows("accept:answer-0-ours"));
}

#[gpui::test]
fn one_click_can_settle_a_conflict_and_one_undo_takes_it_back(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".tmux.conf", cx);
    app.user_settings("editor.accepting_dismisses_other_side = true\n");
    window.click("accept:answer-0-ours");
    assert!(!is_conflicted(&app, ".tmux.conf"));
    let ours = app.file(DOTFILES_ROOT, ".tmux.conf");
    window.click("accept:answer-0-theirs");
    let both = app.file(DOTFILES_ROOT, ".tmux.conf");
    assert!(both.len() > ours.len());

    window.press(Key::Undo);
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), ours);
    assert!(!is_conflicted(&app, ".tmux.conf"));
    window.press(Key::Undo);
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("dismiss:answer-0-ours") && window.shows("dismiss:answer-0-theirs"));
}

/// While the result has the keyboard, undo is the text's own.
#[gpui::test]
fn undoing_the_text_that_settled_a_file_reopens_it(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    accept_both(&mut window, 0);
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.press(Key::Undo);
    assert!(window.focus_is_in(Area::Editor));
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("conflict-file:1 conflict"));
}

#[gpui::test]
fn no_ring_stages_or_unstages_a_file_the_merge_stopped_on(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    // It has no markers to stop it: work-setup deleted it.
    click_ring(&mut window, ".wezterm.lua");
    assert!(window.shows("editor:.wezterm.lua"));
    window.click("row:.tmux.conf");
    accept_both(&mut window, 0);
    window.press(Key::Dismiss);

    click_ring(&mut window, ".tmux.conf");
    assert!(window.shows("editor:.tmux.conf"));
    window.press(Key::Dismiss);
    window.click("ring:stage-all");
    window.click("ring:stage-all");
    let conflicted = STOPPED_ON.map(|it| is_conflicted(&app, it));
    assert_eq!(conflicted, [true, false, true]);
    let changes = app.changes(DOTFILES_ROOT);
    let settled = changes.file(Path::new(".tmux.conf")).unwrap();
    assert_eq!(settled.staging(), Staging::Staged);
}

#[gpui::test]
fn a_file_the_merge_brought_in_stays_staged(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    let staging = |file: &str| {
        let changes = app.changes(DOTFILES_ROOT);
        changes.file(Path::new(file)).unwrap().staging()
    };
    let (brought_in, own) = ("Brewfile", ".zshrc");
    click_ring(&mut window, brought_in);
    assert_eq!(staging(brought_in), Staging::Staged);
    window.click("row:Brewfile");
    window.type_text("s");
    assert_eq!(staging(brought_in), Staging::Staged);

    settle_all(&mut window);
    window.press(Key::Dismiss);
    window.click("ring:stage-all");
    assert_eq!([staging(brought_in), staging(own)], [Staging::Staged; 2]);
    window.click("ring:stage-all");
    assert_eq!(staging(brought_in), Staging::Staged);
    assert_eq!(staging(own), Staging::Unstaged);
}

#[gpui::test]
fn a_file_the_user_staged_doesnt_count_as_merged(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    click_ring(&mut window, ".zshrc");
    let changes = app.changes(DOTFILES_ROOT);
    let own = changes.file(Path::new(".zshrc")).unwrap();
    assert_eq!(own.staging(), Staging::Staged);
    window.click("row:.tmux.conf");
    assert!(window.shows("conflict-files:2 others merged cleanly"));
}

#[gpui::test]
fn a_file_whose_save_failed_settles_when_its_shown_again(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".tmux.conf", cx);
    app.user_settings("editor.save = \"manual\"\n");
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
    accept_both(&mut window, 0);
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("conflict-file:No conflicts left"));

    app.outside_tarkka(|git| git.refuse_writes(None));
    window.press(Key::Dismiss);
    window.click("row:.tmux.conf");
    assert!(!is_conflicted(&app, ".tmux.conf"));
}

#[gpui::test]
fn a_file_put_right_in_another_program_is_marked_resolved(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    write_outside(&mut app, &mut window, ".tmux.conf", "set -g mouse on\n");
    window.click("row:.tmux.conf");
    window.click("button:Mark resolved");
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), "set -g mouse on\n");
}

#[gpui::test]
fn a_file_put_right_in_another_program_starts_over_and_undo_brings_it_back(
    cx: &mut TestAppContext,
) {
    let (mut app, mut window) = merging(cx);
    let conflicted = app.file(DOTFILES_ROOT, ".tmux.conf");
    write_outside(&mut app, &mut window, ".tmux.conf", "set -g mouse on\n");
    window.click("row:.tmux.conf");
    window.click("button:Start over");
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), conflicted);
    assert!(window.shows("conflict-file:1 conflict"));
    assert!(!window.shows("button:Start over"));

    window.press(Key::StepForward);
    window.press(Key::Undo);
    assert!(window.shows("editor:.tmux.conf"));
    assert!(window.shows("button:Mark resolved"));
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), "set -g mouse on\n");
}

/// Tarkka has no answers of it to take back.
#[gpui::test]
fn a_file_settled_before_the_screen_opened_starts_over_and_undo_settles_it_again(
    cx: &mut TestAppContext,
) {
    let (mut app, mut window) = merging(cx);
    let conflicted = app.file(DOTFILES_ROOT, ".tmux.conf");
    write_outside(&mut app, &mut window, ".tmux.conf", "set -g mouse on\n");
    settle_outside(&mut app, &mut window, ".tmux.conf");
    window.click("row:.tmux.conf");
    assert!(window.shows("conflict-file:Settled"));

    window.click("button:Start over");
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), conflicted);
    accept_both(&mut window, 0);
    assert!(!is_conflicted(&app, ".tmux.conf"));

    for _ in 0..3 {
        window.press(Key::Undo);
    }
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), "set -g mouse on\n");
}

#[gpui::test]
fn a_file_staged_with_its_markers_still_in_it_shows_settled(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    settle_outside(&mut app, &mut window, ".tmux.conf");
    window.click("row:.tmux.conf");
    assert!(window.shows("conflict-file:Settled"));
    window.click("button:Start over");
    assert!(window.shows("conflict-file:1 conflict"));
}

#[gpui::test]
fn whats_typed_and_not_saved_goes_when_a_file_starts_over(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    app.user_settings("editor.save = \"manual\"\n");
    let conflicted = app.file(DOTFILES_ROOT, ".tmux.conf");
    window.click("row:.tmux.conf");
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.press(Key::SelectAll);
    window.type_text("mine");
    window.click("button:Start over");
    assert!(window.shows("conflict-file:1 conflict"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), conflicted);
}

/// Another program ended the merge, so Git has no conflict to put back.
#[gpui::test]
fn whats_typed_stays_when_a_file_cant_start_over(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    app.user_settings("editor.save = \"manual\"\n");
    window.click("row:.tmux.conf");
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.press(Key::SelectAll);
    window.type_text("mine");
    app.outside_tarkka(|git| {
        git.abort_merge(Path::new(DOTFILES_ROOT), Trust::Trusted)
            .unwrap()
    });
    window.click("button:Start over");
    assert!(!is_open(&mut window));

    window.open_in_editor(".tmux.conf");
    window.middle_click("tab:.tmux.conf");
    assert!(window.shows("confirm-warning"), "the edits went");
}

#[gpui::test]
fn markers_left_behind_are_stepped_to_and_keep_their_file_from_settling(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    let one = app.file(DOTFILES_ROOT, ".tmux.conf");
    let left = format!("ours\n=======\ntheirs\n>>>>>>> {WORK_SETUP}\n{one}");
    write_outside(&mut app, &mut window, ".tmux.conf", &left);
    window.click("row:.tmux.conf");
    accept_both(&mut window, 0);
    assert!(window.shows("conflict-file:2 markers left"));
    assert!(is_conflicted(&app, ".tmux.conf"));
    window.press(Key::StepForward);
    window.press(Key::StepForward);
    assert!(
        window.shows("editor:.tmux.conf"),
        "it stepped over a marker"
    );

    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.press(Key::SelectAll);
    window.type_text("set -g mouse on");
    window.click("button:Mark resolved");
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), "set -g mouse on");
}

/// It has no markers, so nothing in the text says there's a conflict.
#[gpui::test]
fn a_file_one_side_deleted_opens_the_screen_from_the_editor_too(cx: &mut TestAppContext) {
    let (_, mut window) = merging(cx);
    window.open_in_editor(".wezterm.lua");
    assert!(!is_open(&mut window));
    window.click("button:Resolve");
    assert!(is_open(&mut window));
    assert!(window.shows("editor:.wezterm.lua"));
}

/// They may be lines of the file's own.
#[gpui::test]
fn markers_left_behind_are_asked_about_before_their_file_is_marked_resolved(
    cx: &mut TestAppContext,
) {
    let (mut app, mut window) = merging(cx);
    let one = app.file(DOTFILES_ROOT, ".tmux.conf");
    write_outside(
        &mut app,
        &mut window,
        ".tmux.conf",
        &format!(">>>>>>> a quote\n{one}"),
    );
    window.click("row:.tmux.conf");
    assert!(!window.shows("confirm:Mark resolved"), "a conflict is left");
    accept_both(&mut window, 0);
    window.click("confirm:Mark resolved");
    window.press(Key::Dismiss);
    assert!(window.shows("confirm:Mark resolved"), "it still asks");

    window.click("confirm:Mark resolved");
    window.press(Key::StepBack);
    assert!(window.shows("editor:.gitconfig"));
    window.press(Key::StepForward);
    assert!(window.shows("editor:.tmux.conf"));
    assert!(window.shows("confirm:Mark resolved"), "it still asks");
    window.click("confirm:Mark resolved");
    assert!(is_conflicted(&app, ".tmux.conf"));
    window.click("confirm:Mark resolved anyway?");
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("conflict-file:Settled"));
    let resolved = app.file(DOTFILES_ROOT, ".tmux.conf");
    assert!(resolved.starts_with(">>>>>>> a quote\n") && !resolved.contains("<<<<<<<"));
}

#[gpui::test]
fn a_file_another_program_deleted_is_deleted_or_started_over(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    let conflicted = app.file(DOTFILES_ROOT, ".tmux.conf");
    window.deactivate();
    app.outside_tarkka(|git| git.lose_file(Path::new(DOTFILES_ROOT), ".tmux.conf"));
    window.activate();
    window.click("row:.tmux.conf");
    assert!(window.shows("conflict-file:Not on disk"));
    window.click("button:Delete it");
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert!(window.shows("conflict-file:Deleted in this merge"));

    window.click("button:Start over");
    assert!(is_conflicted(&app, ".tmux.conf"));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), conflicted);
    window.press(Key::Undo);
    assert!(!is_conflicted(&app, ".tmux.conf"));
    assert!(!app.on_disk(DOTFILES_ROOT, ".tmux.conf"));
}

#[gpui::test]
fn a_file_deleted_before_the_screen_opened_shows_the_side_that_deleted_it_accepted(
    cx: &mut TestAppContext,
) {
    let (mut app, mut window) = merging(cx);
    window.deactivate();
    app.outside_tarkka(|git| {
        let file = Path::new(".wezterm.lua");
        git.delete_file(Path::new(DOTFILES_ROOT), Trust::Trusted, file)
            .unwrap();
    });
    window.activate();
    window.click("row:.wezterm.lua");
    assert!(window.shows("result-note:Deletes the file"));
    window.click("undo:answer-0-theirs");
    assert!(is_conflicted(&app, ".wezterm.lua"));
    assert!(app.on_disk(DOTFILES_ROOT, ".wezterm.lua"));
}

#[gpui::test]
fn keeping_a_file_one_side_deleted_settles_it_in_one_answer(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".wezterm.lua", cx);
    let kept = app.file(DOTFILES_ROOT, ".wezterm.lua");
    window.click("dismiss:answer-0-theirs");
    assert!(window.shows("conflict-file:Settled"));
    assert!(!is_conflicted(&app, ".wezterm.lua"));
    assert_eq!(app.file(DOTFILES_ROOT, ".wezterm.lua"), kept);

    window.click("undo:answer-0-theirs");
    assert!(is_conflicted(&app, ".wezterm.lua"));
    assert!(
        window.shows("accept:answer-0-ours"),
        "it took back one side"
    );
}

#[gpui::test]
fn a_file_one_side_deleted_is_kept_or_deleted_in_a_narrow_window_too(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".wezterm.lua", cx);
    window.resize(900., 700.);
    let kept = app.file(DOTFILES_ROOT, ".wezterm.lua");
    window.click("accept:answer-0-theirs");
    assert!(window.shows("deleted-side:Deletes the file"));
    assert!(!app.on_disk(DOTFILES_ROOT, ".wezterm.lua"));

    window.click("undo:answer-0-theirs");
    assert!(is_conflicted(&app, ".wezterm.lua"));
    window.click("accept:answer-0-ours");
    assert!(!is_conflicted(&app, ".wezterm.lua"));
    assert_eq!(app.file(DOTFILES_ROOT, ".wezterm.lua"), kept);
}

#[gpui::test]
fn accepting_a_side_of_a_picture_settles_it_with_that_side(cx: &mut TestAppContext) {
    let (app, mut window) = resolving_icon(cx);
    assert!(window.shows("conflict-file:1 conflict"));
    window.click("accept:answer-0-theirs");
    assert!(window.shows("conflict-file:Settled"));
    assert_eq!(icon_on_disk(&app), icon().theirs);
    assert!(!is_conflicted(&app, "icon.png"));

    window.press(Key::Undo);
    assert!(is_conflicted(&app, "icon.png"));
    assert_eq!(icon_on_disk(&app), icon().ours);

    // Only one can stay, so leaving theirs out takes ours.
    window.click("dismiss:answer-0-theirs");
    assert!(!is_conflicted(&app, "icon.png"));
    assert_eq!(icon_on_disk(&app), icon().ours);
    window.click("undo:answer-0-ours");
    assert!(is_conflicted(&app, "icon.png"));
}

#[gpui::test]
fn a_picture_of_the_users_own_comes_back_when_an_answer_over_it_does(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving_icon(cx);
    assert!(!window.shows("button:Mark resolved"));
    let own = icon().base;
    window.deactivate();
    app.outside_tarkka(|git| {
        git.write_file(Path::new(DOTFILES_ROOT), &icon().path, own.bytes().unwrap())
            .unwrap()
    });
    window.activate();
    assert!(window.shows("preview:128 × 128, 910 B"));

    window.click("accept:answer-0-theirs");
    assert_eq!(icon_on_disk(&app), icon().theirs);
    window.press(Key::Undo);
    assert!(is_conflicted(&app, "icon.png"));
    assert_eq!(icon_on_disk(&app), own);

    window.click("button:Mark resolved");
    assert!(!is_conflicted(&app, "icon.png"));
    assert_eq!(icon_on_disk(&app), own);
}

#[gpui::test]
fn deleting_a_file_one_side_deleted_is_taken_back_with_its_edits(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    let edited = "return { font_size = 15 }\n";
    write_outside(&mut app, &mut window, ".wezterm.lua", edited);
    window.click("row:.wezterm.lua");
    assert!(!window.shows("result-note:Deletes the file"));
    window.click("accept:answer-0-theirs");
    assert!(window.shows("result-note:Deletes the file"));
    assert!(window.shows("conflict-file:Settled"));
    assert!(!app.on_disk(DOTFILES_ROOT, ".wezterm.lua"));

    window.press(Key::StepForward);
    window.press(Key::Undo);
    assert!(window.shows("conflict-file:1 conflict"));
    assert!(is_conflicted(&app, ".wezterm.lua"));
    assert_eq!(app.file(DOTFILES_ROOT, ".wezterm.lua"), edited);
    window.click("accept:answer-0-ours");
    assert_eq!(app.file(DOTFILES_ROOT, ".wezterm.lua"), edited);
}

#[gpui::test]
fn a_file_that_couldnt_be_deleted_is_tried_again_when_its_shown(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".wezterm.lua", cx);
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Delete)));
    window.click("accept:answer-0-theirs");
    assert!(is_conflicted(&app, ".wezterm.lua"));

    app.outside_tarkka(|git| git.refuse_writes(None));
    window.press(Key::Dismiss);
    window.click("row:.wezterm.lua");
    assert!(!is_conflicted(&app, ".wezterm.lua"));
    assert!(!app.on_disk(DOTFILES_ROOT, ".wezterm.lua"));
}

/// Its text is still behind the answer, and saving that would write the file back.
#[gpui::test]
fn nothing_typed_or_undone_brings_a_deleted_file_back(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".wezterm.lua", cx);
    window.click("accept:answer-0-theirs");
    window.press(Key::GoToLine);
    window.type_text("1");
    window.press(Key::Confirm);
    window.press(Key::Undo);
    window.type_text("x");
    window.deactivate();
    assert!(!app.on_disk(DOTFILES_ROOT, ".wezterm.lua"));
}

#[gpui::test]
fn keeping_a_file_thats_gone_from_the_disk_brings_it_back(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    let kept = app.file(DOTFILES_ROOT, ".wezterm.lua");
    window.deactivate();
    app.outside_tarkka(|git| git.lose_file(Path::new(DOTFILES_ROOT), ".wezterm.lua"));
    window.activate();
    window.click("row:.wezterm.lua");
    window.click("accept:answer-0-ours");
    assert!(!is_conflicted(&app, ".wezterm.lua"));
    assert_eq!(app.file(DOTFILES_ROOT, ".wezterm.lua"), kept);
}

#[gpui::test]
fn a_pull_that_stops_opens_the_screen(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.fall_behind(Path::new(DOTFILES_ROOT), WORK_SETUP);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("Pull");
    window.click("menu-item:Merge 1 commit from work-setup in");
    assert!(is_open(&mut window));
    assert!(window.shows("editor:.gitconfig"));
    assert!(window.focus_is_in(Area::ConflictScreen));
}

#[gpui::test]
fn a_slow_merge_that_stops_toasts_unless_its_project_is_shown_again(cx: &mut TestAppContext) {
    for returns in [true, false] {
        let mut app = App::new(cx);
        let mut window = app.open_changes(DOTFILES);
        app.while_git_is_slow(|| {
            window.pick_in_palette("merge into");
            window.type_text(WORK_SETUP);
            window.press(Key::Confirm);
            window.wait(Duration::from_secs(1));
            window.pick_in_palette("project:harbor");
            if returns {
                window.pick_in_palette("project:dotfiles");
            }
        });
        assert_eq!(is_open(&mut window), returns);
        assert_eq!(window.shows("toast"), !returns);
        let left = "toast-note:3 files to settle in dotfiles";
        assert_eq!(window.shows(left), !returns);
    }
}

/// It opens by itself, so it can come while the palette is typed in.
#[gpui::test]
fn the_screen_opening_leaves_the_palette_the_keyboard(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.fall_behind(Path::new(DOTFILES_ROOT), WORK_SETUP);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("Pull");
    app.before_git_answers(|| {
        window.click("menu-item:Merge 1 commit from work-setup in");
        window.press(Key::OpenPalette);
    });
    assert!(is_open(&mut window));
    window.press(Key::Dismiss);
    assert!(window.focus_is_in(Area::ConflictScreen));
}

#[gpui::test]
fn the_last_step_commits_the_merge_but_never_on_space(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    settle_all(&mut window);
    assert!(window.shows("next:Commit merge"));
    window.press(Key::StepForward);
    assert!(app.changes(DOTFILES_ROOT).merging().is_some());

    window.press(Key::Commit);
    let changes = app.changes(DOTFILES_ROOT);
    assert_eq!(changes.commits[0].title, "Merge branch 'work-setup'");
    assert!(is_committed(&app));
    assert!(!is_open(&mut window));
    assert!(window.shows("button:Committed"));
    assert!(window.focus_is_in(Area::Project));
}

/// A slow commit hook leaves time for it.
#[gpui::test]
fn no_answer_changes_while_git_commits(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    settle_all(&mut window);
    // Its answer is the last one given, so it's what undo takes back.
    window.click("row:.tmux.conf");
    window.click("undo:answer-0-ours");
    window.click("accept:answer-0-ours");
    let settled = app.file(DOTFILES_ROOT, ".tmux.conf");
    app.before_git_answers(|| {
        window.press(Key::Commit);
        window.click("undo:answer-0-ours");
        window.press(Key::Undo);
        type_in_result(&mut window, "# too late");
    });
    // Longer than auto-save waits.
    window.wait(Duration::from_secs(5));
    assert!(is_committed(&app));
    assert_eq!(app.file(DOTFILES_ROOT, ".tmux.conf"), settled);
    assert!(!window.shows("toast"));
}

#[gpui::test]
fn a_slow_commit_shows_on_the_last_step_and_toasts_only_why_it_failed(cx: &mut TestAppContext) {
    for refused in [None, Some(RefusedWrite::Commit)] {
        let (mut app, mut window) = merging(cx);
        settle_all(&mut window);
        app.outside_tarkka(|git| git.refuse_writes(refused));
        app.while_git_is_slow(|| {
            window.press(Key::Commit);
            window.wait(Duration::from_secs(1));
            assert!(window.shows("next:Committing…") && !window.shows("toast"));
        });
        assert_eq!(is_committed(&app), refused.is_none());
        assert_eq!(window.shows("button:Committed"), refused.is_none());
        assert_eq!(window.shows("toast:Couldn't commit"), refused.is_some());
        assert_eq!(window.shows("toast"), refused.is_some());
    }
}

/// The box doesn't show on the screen, so nobody would see it go in the merge.
#[gpui::test]
fn a_message_typed_before_the_merge_isnt_the_merges(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("input:Commit message");
    window.type_text("Speed up the prompt");
    window.pick_in_palette("merge into");
    window.type_text(WORK_SETUP);
    window.press(Key::Confirm);
    settle_all(&mut window);
    window.click("next:Commit merge");
    let changes = app.changes(DOTFILES_ROOT);
    assert_eq!(changes.commits[0].title, "Merge branch 'work-setup'");
    assert!(window.shows("commit-message:Speed up the prompt"));
}

#[gpui::test]
fn a_second_window_opens_the_screen_and_drops_the_merges_message(cx: &mut TestAppContext) {
    for aborts in [false, true] {
        let mut app = App::new(cx);
        let mut second = app.open_changes(DOTFILES);
        let mut window = app.open_changes(DOTFILES);
        window.pick_in_palette("merge into");
        window.type_text(WORK_SETUP);
        window.press(Key::Confirm);
        assert!(is_open(&mut second));
        second.click("leave-conflicts");
        assert!(second.shows("commit-message:Merge branch 'work-setup'"));
        if aborts {
            window.click("confirm:Abort merge");
            window.click("confirm:Abort merge?");
        } else {
            settle_all(&mut window);
            window.click("next:Commit merge");
        }
        assert!(second.shows("commit-message:"));
    }
}

#[gpui::test]
fn a_message_typed_for_the_merge_is_the_merges(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    window.click("input:Commit message");
    window.type_text("Bring the work setup over");
    settle_all(&mut window);
    window.click("next:Commit merge");
    let changes = app.changes(DOTFILES_ROOT);
    assert_eq!(changes.commits[0].title, "Bring the work setup over");
    assert!(window.shows("commit-message:"));
}

#[gpui::test]
fn whats_typed_after_a_file_settled_is_in_the_merge(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    settle_all(&mut window);
    window.click("row:.gitconfig");
    type_in_result(&mut window, "# saved here\n");
    window.deactivate();
    window.activate();
    let changes = app.changes(DOTFILES_ROOT);
    let saved = changes.file(Path::new(".gitconfig")).unwrap();
    assert_eq!(saved.staging(), Staging::Staged);

    app.user_settings("editor.save = \"manual\"\n");
    window.click("row:.tmux.conf");
    type_in_result(&mut window, "# saved by the commit\n");
    window.press(Key::Commit);
    assert!(is_committed(&app));
    assert!(
        app.file(DOTFILES_ROOT, ".tmux.conf")
            .starts_with("# saved by the commit")
    );
}

#[gpui::test]
fn a_file_that_cant_be_saved_stops_the_commit(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    app.user_settings("editor.save = \"manual\"\n");
    settle_all(&mut window);
    window.click("row:.tmux.conf");
    type_in_result(&mut window, "# more\n");
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
    window.click("next:Commit merge");
    assert!(app.changes(DOTFILES_ROOT).merging().is_some());
    assert!(window.shows("next:Commit merge"), "it never came back");
    app.outside_tarkka(|git| git.refuse_writes(None));
    window.click("next:Commit merge");
    assert!(app.changes(DOTFILES_ROOT).merging().is_none());
}

#[gpui::test]
fn abort_asks_and_esc_takes_the_question_back_before_it_leaves(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    window.click("confirm:Abort merge");
    assert!(window.shows("confirm:Abort merge?"));
    window.press(Key::Dismiss);
    assert!(window.shows("confirm:Abort merge"));
    window.click("accept:answer-0-ours");
    window.click("confirm:Abort merge");
    assert!(window.shows("confirm:Abort and lose your answers?"));

    window.click("confirm:Abort and lose your answers?");
    assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
    assert!(!is_open(&mut window));
    assert!(window.shows("confirm:Aborted"));
    assert!(window.focus_is_in(Area::Project));
}

#[gpui::test]
fn abort_warns_of_losing_whats_typed_in_a_result(cx: &mut TestAppContext) {
    let (app, mut window) = resolving(".tmux.conf", cx);
    let line = conflicts_in(&app, ".tmux.conf")[0];
    type_on_line(&mut window, line, "x");
    window.click("confirm:Abort merge");
    assert!(window.shows("confirm:Abort and lose your answers?"));
}

/// Another program ends the merge and starts one onto a new commit, before Tarkka looks again.
#[gpui::test]
fn nothing_asked_or_answered_carries_over_to_the_next_merge(cx: &mut TestAppContext) {
    let (mut app, mut window) = resolving(".tmux.conf", cx);
    window.click("accept:answer-0-ours");
    window.click("dismiss:answer-0-theirs");
    window.click("confirm:Abort merge");
    assert!(window.shows("confirm:Abort and lose your answers?"));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(DOTFILES_ROOT);
        git.abort_merge(root, Trust::Trusted).unwrap();
        git.write_file(root, Path::new("notes.md"), b"new\n")
            .unwrap();
        git.set_staged(root, Trust::Trusted, &["notes.md".into()], true)
            .unwrap();
        git.commit(root, Trust::Trusted, "Add notes").unwrap();
        git.merge(root, Trust::Trusted, WORK_SETUP).unwrap();
    });
    window.activate();
    assert!(window.shows("confirm:Abort merge"));
    window.click("row:.tmux.conf");
    assert!(window.shows("accept:answer-0-ours"));
    window.click("confirm:Abort merge");
    assert!(window.shows("confirm:Abort merge?"), "no answer is left");
}

/// Its tab has the same text, with the answers in it.
#[gpui::test]
fn an_abort_drops_answers_that_werent_saved_in_an_open_file_too(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(DOTFILES, ".gitconfig");
    let before = app.file(DOTFILES_ROOT, ".gitconfig");
    window.pick_in_palette("merge into");
    window.type_text(WORK_SETUP);
    window.press(Key::Confirm);
    // One of two, before auto-save's delay passes.
    accept_both(&mut window, 0);
    window.click("confirm:Abort merge");
    window.click("confirm:Abort and lose your answers?");
    assert!(app.changes(DOTFILES_ROOT).in_progress.is_none());
    assert!(window.shows("confirm:Aborted"));

    window.deactivate();
    window.activate();
    assert_eq!(app.file(DOTFILES_ROOT, ".gitconfig"), before);
    assert!(!window.shows("toast"), "the file couldn't be saved");
}

/// The mock people are shown, from the pull to the merge commit.
#[cfg(feature = "mocks")]
#[gpui::test]
fn the_working_demo_plays_to_the_merge_commit(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app
        .open_demo("conflict_screen/working_demo")
        .expect("the demo exists");
    window.resize(1920., 1080.);
    window.click("Pull");
    window.click("menu-item:Merge 1 commit from work-setup in");
    assert!(is_open(&mut window));
    settle_all(&mut window);
    window.press(Key::Commit);
    assert!(!is_open(&mut window));
    assert!(window.shows("button:Committed"));
    assert!(!window.shows("row:.gitconfig"));
}
