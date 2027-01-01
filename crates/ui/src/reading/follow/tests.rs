use std::{
    cell::Cell,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui::{
    AppContext as _, InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, TestAppContext, VisualTestContext, size,
};
use model::{
    FileStatus, ReviewPlace,
    fixtures::{self, reading::uncommitted_file},
};

use super::*;
use crate::{
    reading::{
        ReadingEvent, Subject,
        comments::Comment,
        lines::{PageRow, RowKind},
        moving::GLIDE,
        picking::Drag,
        tests::{before_next_frame, number},
    },
    test_support::{init, px, run_frames, secondary},
};

/// Lines named after `name`, long enough that a file has folds and fills the page.
fn numbered(name: &str, lines: Range<usize>) -> String {
    lines.map(|line| format!("{name} {line}\n")).collect()
}

/// A file whose lines 30 to 39 are new.
fn file(path: &str, cx: &mut App) -> ReadFile {
    let old = numbered(path, 0..30) + &numbered(path, 40..80);
    read_file(path, &old, &numbered(path, 0..80), cx)
}

fn read_file(path: &str, old: &str, new: &str, cx: &mut App) -> ReadFile {
    let file = uncommitted_file(path, old, new, cx);
    ReadFile {
        change: file.change,
        document: Some(file.document),
        failed: None,
    }
}

/// Shows three files, a.rs to c.rs, and returns them too.
fn page(cx: &mut TestAppContext) -> (Entity<ReadingView>, Vec<ReadFile>, &mut VisualTestContext) {
    init(cx);
    let files: Vec<_> = cx.update(|cx| ["a.rs", "b.rs", "c.rs"].map(|it| file(it, cx)).into());
    let (view, cx) = cx.add_window_view(|_, cx| {
        let projects = cx.new(|_| fixtures::clean_projects());
        ReadingView::new(
            Subject::Uncommitted,
            files.clone(),
            Vec::new(),
            projects,
            cx,
        )
        .listed_beside()
    });
    cx.simulate_resize(size(px(1000.), px(500.)));
    cx.update(|window, cx| {
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
    });
    settle(cx);
    (view, files, cx)
}

fn settle(cx: &mut VisualTestContext) {
    run_frames(cx, Duration::from_millis(400));
}

fn go_to(view: &Entity<ReadingView>, path: &str, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        let mut files = view.files.iter();
        let file = files.position(|file| file.file.change.path == Path::new(path));
        view.go_to_file(file.unwrap(), window, cx);
    });
    settle(cx);
}

fn write(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("c");
    cx.simulate_input(text);
}

fn comment(view: &Entity<ReadingView>, path: &str, text: &str, cx: &mut VisualTestContext) {
    go_to(view, path, cx);
    write(text, cx);
    cx.simulate_keystrokes(&secondary("enter"));
    settle(cx);
}

/// Replaces the first `was`.
fn edit(view: &Entity<ReadingView>, path: &str, was: &str, text: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        let mut files = view.files.iter();
        let file = files.find(|file| file.file.change.path == Path::new(path));
        let document = file.and_then(|file| file.file.document.clone()).unwrap();
        document.update(cx, |document, cx| {
            let start = document.text().to_string().find(was).unwrap();
            document.edit(start..start + was.len(), text, cx);
        });
    });
    settle(cx);
}

fn set_files(view: &Entity<ReadingView>, files: &[&ReadFile], cx: &mut VisualTestContext) {
    let files = files.iter().map(|&file| file.clone()).collect();
    view.update(cx, |view, cx| view.set_files(files, cx));
    settle(cx);
}

/// Reads the one comment that isn't sent.
fn only<T>(
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
    read: impl FnOnce(&ReadingView, &Comment) -> T,
) -> T {
    view.read_with(cx, |view, _| {
        let unsent: Vec<_> = view.comments.unsent().collect();
        assert_eq!(unsent.len(), 1);
        read(view, unsent[0])
    })
}

/// The text of the line the only comment is under, or `None` once it's on old code.
fn commented(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Option<String> {
    only(view, cx, |view, comment| {
        let (_, last) = comment.lines()?;
        let file = comment.file.unwrap();
        let row = view.lines.row_of(file, last).expect("its line shows");
        assert_eq!(view.lines.rows[row + 1].kind, RowKind::Comment(comment.id));
        Some(view.files[file].texts.as_ref().unwrap().line(last))
    })
}

/// Returns the file being read, and the text of the row at the top of the page with how far past it
/// that is.
fn place(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> (PathBuf, String, Pixels) {
    view.read_with(cx, |view, _| {
        let (row, past) = view.top().unwrap();
        let row = &view.lines.rows[row];
        let texts = view.files[row.file].texts.as_ref().unwrap();
        let text = row.line().map(|line| texts.line(line));
        let reading = view.reading().unwrap().to_owned();
        (reading, text.unwrap_or_default(), past)
    })
}

#[gpui::test]
fn a_comment_goes_with_its_lines_until_they_change(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    comment(&view, "b.rs", "Why ten?", cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 30"));

    edit(&view, "b.rs", "b.rs 2\n", "two\nmore\nlines\n", cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 30"));

    edit(&view, "b.rs", "b.rs 30", "thirty", cx);
    assert_eq!(commented(&view, cx), None);
    only(&view, cx, |_, comment| {
        let place = &comment.thread.place;
        assert!(matches!(place, ReviewPlace::Outdated(diff) if diff.ends_with("+b.rs 30")));
    });
}

#[gpui::test]
fn a_comment_on_several_lines_is_on_old_code_once_one_comes_between_them(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    go_to(&view, "b.rs", cx);
    cx.simulate_keystrokes("shift-down");
    write("Both of these", cx);
    cx.simulate_keystrokes(&secondary("enter"));
    settle(cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 31"));
    edit(&view, "b.rs", "b.rs 31", "between\nb.rs 31", cx);
    assert_eq!(commented(&view, cx), None);
}

#[gpui::test]
fn a_comment_on_a_removed_line_is_on_old_code_once_the_line_is_back(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    edit(&view, "b.rs", "b.rs 50\n", "", cx);
    view.update_in(cx, |view, window, cx| {
        let mut changes = view.lines.changes.iter();
        let removed = changes.position(|change| {
            let line = view.lines.rows[change.rows.start].line();
            matches!(line, Some(DiffLine::Old(_)))
        });
        view.go_to_change(removed.unwrap(), window, cx);
    });
    settle(cx);
    write("Still needed", cx);
    cx.simulate_keystrokes(&secondary("enter"));
    settle(cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 50"));

    edit(&view, "b.rs", "b.rs 2\n", "two\n", cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 50"));
    edit(&view, "b.rs", "b.rs 51\n", "b.rs 50\nb.rs 51\n", cx);
    assert_eq!(commented(&view, cx), None);
}

#[gpui::test]
fn a_comment_waits_out_a_conflict_and_goes_where_its_lines_went(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    comment(&view, "b.rs", "Why ten?", cx);
    let mut conflicted = files[1].clone();
    conflicted.change.worktree = Some(FileStatus::Conflicted);
    set_files(&view, &[&files[0], &conflicted, &files[2]], cx);
    edit(&view, "b.rs", "b.rs 2\n", "two\nmore\n", cx);
    set_files(&view, &[&files[0], &files[1], &files[2]], cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 30"));
}

#[gpui::test]
fn what_you_wrote_on_a_file_stays_once_the_file_goes(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    go_to(&view, "b.rs", cx);
    write("Half a thought", cx);
    set_files(&view, &[&files[0], &files[2]], cx);
    let outdated = |view: &ReadingView, comment: &Comment| {
        assert_eq!(
            (comment.file, comment.text()),
            (None, "Half a thought".into())
        );
        assert!(
            matches!(&comment.thread.place, ReviewPlace::Outdated(diff) if diff.ends_with("+b.rs 30"))
        );
        assert!(view.writing.is_none());
    };
    only(&view, cx, outdated);

    // The keys work again, and the list has it even with no files left.
    cx.simulate_keystrokes("?");
    assert!(view.read_with(cx, |view, _| view.keys_open));
    set_files(&view, &[], cx);
    only(&view, cx, outdated);
    let button = cx.debug_bounds("button:Comments 1").unwrap();
    crate::test_support::click(cx, button.center());
    settle(cx);
    assert!(cx.debug_bounds("comments").is_some());
}

#[gpui::test]
fn a_draft_goes_with_its_lines_while_its_typed(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    go_to(&view, "b.rs", cx);
    write("Why ", cx);
    edit(&view, "b.rs", "b.rs 2\n", "two\nmore\n", cx);
    edit(&view, "a.rs", "a.rs 30", "thirty\nmore", cx);
    cx.simulate_input("ten?");
    // Even its own line changing doesn't close the box.
    edit(&view, "b.rs", "b.rs 30", "thirty", cx);
    let written = view.read_with(cx, |view, cx| view.written(cx));
    let line = DiffLine::New(31);
    assert_eq!(written, Some(("Why ten?".into(), (line, line))));
}

#[gpui::test]
fn the_page_stays_put_as_files_come_and_go_around_it(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    go_to(&view, "b.rs", cx);
    let before = place(&view, cx);
    assert_eq!(before.0, Path::new("b.rs"));
    let new = cx.update(|_, cx| file("aa.rs", cx));

    set_files(&view, &[&files[0], &new, &files[1], &files[2]], cx);
    assert_eq!(place(&view, cx), before);
    set_files(&view, &[&files[1], &files[2]], cx);
    assert_eq!(place(&view, cx), before);
    edit(&view, "b.rs", "b.rs 2\n", "", cx);
    assert_eq!(place(&view, cx), before);

    // Its own file going leaves the page at the next one.
    set_files(&view, &[&files[0], &files[2]], cx);
    let (reading, ..) = place(&view, cx);
    assert_eq!(reading, Path::new("c.rs"));
}

#[gpui::test]
fn a_comment_at_the_top_stays_there_as_lines_are_added_above_it(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    comment(&view, "b.rs", "Why ten?", cx);
    view.update(cx, |view, cx| {
        let is_comment = |row: &PageRow| matches!(row.kind, RowKind::Comment(_));
        let row = view.lines.rows.iter().position(is_comment).unwrap();
        view.scroll.jump_to(-view.geometry.top(row) - px(5.));
        cx.notify();
    });
    settle(cx);
    let at_top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let (row, past) = view.top().unwrap();
            (view.lines.rows[row].kind.clone(), past)
        })
    };
    let before = at_top(cx);
    assert!(matches!(before.0, RowKind::Comment(_)));
    edit(&view, "b.rs", "b.rs 2\n", "two\nmore\nlines\n", cx);
    assert_eq!(at_top(cx), before);
}

#[gpui::test]
fn a_comment_goes_with_its_file_to_the_name_git_gives_it(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    comment(&view, "b.rs", "Why ten?", cx);
    // Git lists a rename as a file at the new path, whose document is another.
    let mut renamed = cx.update(|_, cx| {
        let old = numbered("b.rs", 0..30) + &numbered("b.rs", 40..80);
        read_file("moved.rs", &old, &numbered("b.rs", 0..80), cx)
    });
    renamed.change.renamed_from = Some("b.rs".into());
    renamed.change.index = Some(FileStatus::Renamed);
    set_files(&view, &[&files[0], &files[2], &renamed], cx);
    assert_eq!(commented(&view, cx).as_deref(), Some("b.rs 30"));
    let file = only(&view, cx, |_, comment| comment.file);
    assert_eq!(file, Some(2));
}

#[gpui::test]
fn closing_the_comments_goes_back_to_where_the_page_was_among_other_lines(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    comment(&view, "c.rs", "Why ten?", cx);
    go_to(&view, "b.rs", cx);
    let before = place(&view, cx);
    let button = cx.debug_bounds("button:Comments 1").unwrap();
    crate::test_support::click(cx, button.center());
    cx.simulate_keystrokes("space");
    settle(cx);
    assert_eq!(place(&view, cx).0, Path::new("c.rs"));
    edit(&view, "a.rs", "a.rs 30", "thirty\nmore\nlines", cx);
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(place(&view, cx), before);
}

fn click(button: &'static str, cx: &mut VisualTestContext) {
    let button = cx.debug_bounds(button).expect(button);
    crate::test_support::click(cx, button.center());
    settle(cx);
}

#[gpui::test]
fn copied_comments_come_back_as_they_were_where_their_lines_went(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    // Tall enough to show the open comment's buttons.
    cx.simulate_resize(size(px(1000.), px(900.)));
    for path in ["a.rs", "b.rs", "c.rs"] {
        comment(&view, path, "Why ten?", cx);
    }
    click("button:Comments 3", cx);
    cx.simulate_keystrokes("space x");
    settle(cx);
    click("button:Copy and discard this", cx);
    click("button:Copy and discard 2", cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.comments.unsent().count()),
        0
    );

    edit(&view, "b.rs", "b.rs 2\n", "two\nmore\nlines\n", cx);
    edit(&view, "c.rs", "c.rs 30", "thirty", cx);
    cx.simulate_keystrokes(&format!("{0} {0}", secondary("z")));
    settle(cx);
    let back = view.read_with(cx, |view, _| {
        let unsent = view.comments.unsent().map(|comment| {
            let texts = view.files[comment.file.unwrap()].texts.as_ref().unwrap();
            let line = comment.lines().map(|(_, last)| texts.line(last));
            (line, comment.included)
        });
        unsent.collect::<Vec<_>>()
    });
    let on = |line: &str| Some(line.to_string());
    let expected = [(on("a.rs 30"), false), (on("b.rs 30"), true), (None, true)];
    assert_eq!(back, expected);
}

#[gpui::test]
fn copying_the_last_comment_goes_back_to_where_the_page_was(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    // How far down the window the last file's change is.
    let down = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let row = view.lines.row_of(2, DiffLine::New(30)).unwrap();
            view.geometry.top(row) - view.scroll_top()
        })
    };
    let start_a_glide = |cx: &mut VisualTestContext| {
        run_frames(cx, GLIDE / 3);
        assert!(view.read_with(cx, |view, _| view.scroll.is_gliding()));
    };
    for gliding in [false, true] {
        comment(&view, "a.rs", "Why ten?", cx);
        go_to(&view, "c.rs", cx);
        let before = down(cx);
        click("button:Comments 1", cx);
        cx.simulate_keystrokes("space");
        match gliding {
            true => start_a_glide(cx),
            false => settle(cx),
        }
        assert_ne!(down(cx), before);
        click("button:Copy and discard this", cx);
        assert!(cx.debug_bounds("comments").is_none());
        assert_eq!(down(cx), before, "open, gliding: {gliding}");

        // With no comment open, the page is there already, or on its way.
        comment(&view, "a.rs", "Why ten?", cx);
        if !gliding {
            go_to(&view, "c.rs", cx);
        }
        click("button:Comments 1", cx);
        if gliding {
            view.update_in(cx, |view, window, cx| view.go_to_file(2, window, cx));
            start_a_glide(cx);
        }
        click("button:Copy and discard 1", cx);
        assert_eq!(down(cx), before, "gliding: {gliding}");
    }
}

/// Goes to the replacement in a file that has two lines added further down, and does `then` there
/// before the replacement is undone.
fn undo_a_replacement(
    then: impl FnOnce(&mut VisualTestContext),
    cx: &mut TestAppContext,
) -> (Entity<ReadingView>, &mut VisualTestContext) {
    let (view, files, cx) = page(cx);
    let old = numbered("d.rs", 0..80);
    let new = (old.replace("d.rs 10\n", "ten\n"))
        .replace("d.rs 30\n", "d.rs 30\nadded first\n")
        .replace("d.rs 60\n", "d.rs 60\nadded second\n");
    let replaced = cx.update(|_, cx| read_file("d.rs", &old, &new, cx));
    set_files(&view, &[&files[0], &replaced], cx);
    go_to(&view, "d.rs", cx);
    then(cx);
    edit(&view, "d.rs", "ten\n", "d.rs 10\n", cx);
    (view, cx)
}

#[gpui::test]
fn undoing_the_change_being_read_goes_to_the_one_after_it(cx: &mut TestAppContext) {
    let (view, cx) = undo_a_replacement(|_| {}, cx);
    let reading = view.read_with(cx, |view, _| {
        let row = view.lines.changes[view.current].rows.start;
        let line = view.lines.rows[row].line().unwrap();
        view.files[1].texts.as_ref().unwrap().line(line)
    });
    assert_eq!(reading, "added first");
}

#[gpui::test]
fn a_draft_on_a_removed_line_stays_on_it_once_the_line_is_back(cx: &mut TestAppContext) {
    let (view, cx) = undo_a_replacement(|cx| write("Why ten?", cx), cx);
    let written = view.read_with(cx, |view, cx| view.written(cx));
    let line = DiffLine::New(10);
    assert_eq!(written, Some(("Why ten?".into(), (line, line))));
}

#[gpui::test]
fn a_draft_put_away_leaves_the_keyboard_where_it_went_meanwhile(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    go_to(&view, "b.rs", cx);
    write("Half a thought", cx);
    let elsewhere = cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
        elsewhere
    });
    set_files(&view, &[&files[0], &files[2]], cx);
    assert!(cx.update(|window, _| elsewhere.is_focused(window)));
}

#[gpui::test]
fn a_fold_opened_between_an_edit_and_the_next_frame_loses_none_of_it(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    comment(&view, "b.rs", "Why ten?", cx);
    let page = view.clone();
    cx.update(|_, cx| {
        let document = files[1].document.as_ref().unwrap();
        let open = move |_, cx: &mut App| page.update(cx, |page, cx| page.reveal(1, 5..10, cx));
        cx.observe(document, open).detach();
    });
    edit(&view, "b.rs", "b.rs 30\n", "more\nlines\nb.rs 30\n", cx);
    run_frames(cx, Duration::from_secs(2));
    let line = DiffLine::New(32);
    let lines = only(&view, cx, |_, comment| comment.lines());
    assert_eq!(lines, Some((line, line)));
}

#[gpui::test]
fn the_pointer_picks_no_line_that_took_the_place_of_the_one_under_it(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    let (a, b, c) = (&files[0], &files[1], &files[2]);
    // With only a.rs the page ends above the line, and without it the line's row is another's.
    for left in [vec![a], vec![b, c]] {
        set_files(&view, &[a, b, c], cx);
        go_to(&view, "b.rs", cx);
        let position = number(1, DiffLine::New(35), &view, cx);
        let press = |button| MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        let drag = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        };
        let events = [
            press(MouseButton::Left).to_platform_input(),
            press(MouseButton::Right).to_platform_input(),
            drag.to_platform_input(),
        ];
        for event in events {
            set_files(&view, &[a, b, c], cx);
            go_to(&view, "b.rs", cx);
            let mut moved = None;
            let change = |view: &mut ReadingView, cx: &mut Context<ReadingView>| {
                view.set_files(left.iter().map(|&file| file.clone()).collect(), cx);
                view.pick_change(0);
                view.drag = Some(Drag::Pick);
                moved = view.pick;
            };
            before_next_frame(&view, change, event, cx);
            view.update(cx, |view, _| {
                assert_eq!(view.pick, moved);
                assert!(view.line_menu.key().is_none());
                view.drag = None;
            });
        }
    }
}

#[gpui::test]
fn a_click_leaves_the_file_that_took_the_place_of_its_own_alone(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    let (a, b, c) = (&files[0], &files[1], &files[2]);
    view.update(cx, |view, _| view.listed_beside = false);
    cx.simulate_resize(size(px(1000.), px(900.)));
    let staged = Rc::new(Cell::new(false));
    let asked = staged.clone();
    let _staged = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event, _| {
            asked.set(asked.get() || matches!(event, ReadingEvent::ToggleStaged(_)))
        })
    });
    for left in [vec![a], vec![b, c]] {
        for target in ["button:Stage", "row-selected:b.rs", "button:All"] {
            set_files(&view, &[a, b, c], cx);
            go_to(&view, "b.rs", cx);
            let position = cx.debug_bounds(target).expect(target).center();
            cx.simulate_mouse_move(position, None, Modifiers::none());
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
            let change = |view: &mut ReadingView, cx: &mut Context<ReadingView>| {
                view.set_files(left.iter().map(|&file| file.clone()).collect(), cx);
                view.set_current(0, cx);
            };
            let release = MouseUpEvent {
                position,
                click_count: 1,
                ..Default::default()
            };
            before_next_frame(&view, change, release.to_platform_input(), cx);
            assert!(!staged.get(), "{target}");
            view.read_with(cx, |view, _| {
                assert_eq!(view.current, 0, "{target}");
                assert!(view.files.iter().all(|file| file.revealed.is_empty()));
            });
        }
    }
}

#[gpui::test]
fn a_press_on_a_file_isn_t_released_on_the_one_that_took_its_place(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    let (a, b, c) = (&files[0], &files[1], &files[2]);
    view.update(cx, |view, _| view.listed_beside = false);
    cx.simulate_resize(size(px(1000.), px(900.)));
    let staged = Rc::new(Cell::new(false));
    let asked = staged.clone();
    let _staged = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event, _| {
            asked.set(asked.get() || matches!(event, ReadingEvent::ToggleStaged(_)))
        })
    });
    for (target, then) in [("button:Stage", "c.rs"), ("row-selected:b.rs", "a.rs")] {
        set_files(&view, &[a, b, c], cx);
        go_to(&view, "b.rs", cx);
        let position = cx.debug_bounds(target).expect(target).center();
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        set_files(&view, &[a, c], cx);
        go_to(&view, then, cx);
        let before = view.read_with(cx, |view, _| view.current);
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        settle(cx);
        assert!(!staged.get(), "{target}");
        let after = view.read_with(cx, |view, _| view.current);
        assert_eq!(after, before, "{target}");
    }
}

#[gpui::test]
fn reaching_the_title_of_a_file_that_just_left_keeps_the_page_going(cx: &mut TestAppContext) {
    let (view, files, cx) = page(cx);
    // All three show at once, so that nothing takes the place of the last one's title.
    cx.simulate_resize(size(px(1000.), px(1400.)));
    settle(cx);
    let title = cx.debug_bounds("reading-file:c.rs").unwrap();
    let reach = MouseMoveEvent {
        position: title.center(),
        pressed_button: None,
        modifiers: Modifiers::none(),
    };
    let leave = |view: &mut ReadingView, cx: &mut Context<ReadingView>| {
        view.set_files(vec![files[0].clone()], cx)
    };
    before_next_frame(&view, leave, reach.to_platform_input(), cx);
    edit(&view, "a.rs", "a.rs 30\n", "more\na.rs 30\n", cx);
    let rows = view.read_with(cx, |view, _| view.lines.changes[0].rows.len());
    assert_eq!(rows, 11);
}
