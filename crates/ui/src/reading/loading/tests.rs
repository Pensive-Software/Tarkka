use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gpui::{App, Entity, Pixels, TestAppContext, VisualTestContext, size};
use model::{FileStatus, fixtures::reading};

use super::*;
use crate::test_support::{click, init, px, run_frames, secondary};

type Asked = Rc<RefCell<Vec<ReadingEvent>>>;

/// A page still reading its files, with what it asks for.
fn page(
    subject: Subject,
    cx: &mut TestAppContext,
) -> (Entity<ReadingView>, Asked, &mut VisualTestContext) {
    init(cx);
    let (view, cx) =
        cx.add_window_view(|_, cx| ReadingView::still_reading(subject, cx).listed_beside());
    cx.simulate_resize(size(px(1000.), px(800.)));
    let asked = Asked::default();
    cx.update(|window, cx| {
        let asked = asked.clone();
        cx.subscribe(&view, move |_, event: &ReadingEvent, _| {
            asked.borrow_mut().push(event.clone())
        })
        .detach();
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
    });
    (view, asked, cx)
}

/// Finishes reading the everyday sample as uncommitted, after `change` has had it.
fn load(
    view: &Entity<ReadingView>,
    change: impl FnOnce(&mut Vec<ReadFile>),
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| {
        let mut files = reading::everyday(cx)
            .into_iter()
            .map(|file| {
                let mut change = file.change;
                change.worktree = change.index.take();
                ReadFile {
                    change,
                    document: Some(file.document),
                    failed: None,
                }
            })
            .collect();
        change(&mut files);
        view.loaded(files, Vec::new(), cx);
    });
    run_frames(cx, Duration::from_millis(400));
}

fn loading(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Loading {
    view.read_with(cx, |view, _| view.loading.clone())
}

#[gpui::test]
fn a_spinner_shows_only_once_reading_is_slow(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    run_frames(cx, SLOW - Duration::from_millis(50));
    assert_eq!(loading(&view, cx), Loading::Waiting);
    run_frames(cx, Duration::from_millis(100));
    assert_eq!(loading(&view, cx), Loading::Slow);
    load(&view, |_| {}, cx);
    let after_spinner = true;
    assert_eq!(loading(&view, cx), Loading::Done { after_spinner });
}

#[gpui::test]
fn files_read_in_time_never_show_a_spinner(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    run_frames(cx, SLOW * 2);
    let after_spinner = false;
    assert_eq!(loading(&view, cx), Loading::Done { after_spinner });
}

#[gpui::test]
fn files_keep_the_order_they_have_beside_the_page(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |files| files.reverse(), cx);
    let first = view.read_with(cx, |view, _| view.reading().map(ToOwned::to_owned));
    assert_eq!(first, Some(PathBuf::from("crates/ferry/tests/holds.rs")));
}

#[gpui::test]
fn s_stages_the_file_being_read_and_space_only_moves_on(cx: &mut TestAppContext) {
    let (view, asked, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    cx.simulate_keystrokes("space");
    assert!(asked.borrow().is_empty());
    let reading = view.read_with(cx, |view, _| view.reading().map(ToOwned::to_owned));
    cx.simulate_keystrokes("s");
    let staged = match asked.borrow().as_slice() {
        [ReadingEvent::ToggleStaged(path)] => Some(path.clone()),
        _ => None,
    };
    assert_eq!(staged, reading);
}

#[gpui::test]
fn s_does_nothing_in_a_commit(cx: &mut TestAppContext) {
    let commit = Subject::Commit {
        sha: "a81be07".into(),
        title: "Hold boats for late trains".into(),
    };
    let (view, asked, cx) = page(commit, cx);
    load(&view, |_| {}, cx);
    cx.simulate_keystrokes("s");
    assert!(asked.borrow().is_empty());
}

#[gpui::test]
fn files_that_cannot_be_read_yet_are_stepped_to_but_never_count_as_read(cx: &mut TestAppContext) {
    let (view, asked, cx) = page(Subject::Uncommitted, cx);
    let block = |files: &mut Vec<ReadFile>| {
        files.truncate(3);
        files[0].document = None;
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
        files[1].change.worktree = Some(FileStatus::Conflicted);
    };
    load(&view, block, cx);
    run_frames(cx, Duration::from_secs(2));
    assert_eq!(view.read_with(cx, |view, _| view.current_file()), 0);
    cx.simulate_keystrokes("space");
    run_frames(cx, Duration::from_millis(400));
    assert_eq!(view.read_with(cx, |view, _| view.current_file()), 1);
    // One with conflicts is staged by resolving them.
    cx.simulate_keystrokes("s");
    assert!(asked.borrow().is_empty());
    assert_eq!(view.read_with(cx, |view, _| view.read_in(0..2)), 0);
}

/// The file of the change being read, which of its changes that is, and the row at the top of the
/// page with how far past it the page is.
fn place(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> (usize, usize, usize, Pixels) {
    view.read_with(cx, |view, _| {
        let file = view.current_file();
        let nth = view.current - view.lines.changes_in(file).start;
        let row = view.geometry.row_at(view.scroll_top());
        let past = view.scroll_top() - view.geometry.top(row);
        let above = view.lines.rows[row].file;
        (file, nth, row - view.lines.header(above), past)
    })
}

#[gpui::test]
fn reading_a_failed_file_again_keeps_the_rest_of_the_page(cx: &mut TestAppContext) {
    let (view, asked, cx) = page(Subject::Uncommitted, cx);
    let mut readable = None;
    let fail = |files: &mut Vec<ReadFile>| {
        readable = files[0].document.take();
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
    };
    load(&view, fail, cx);
    for _ in 0..6 {
        cx.simulate_keystrokes("space");
        run_frames(cx, Duration::from_millis(400));
    }
    cx.simulate_keystrokes("c");
    cx.simulate_input("Hold it for how long?");
    cx.simulate_keystrokes(&secondary("enter"));
    cx.simulate_keystrokes("c");
    cx.simulate_input("Never mind");
    cx.simulate_keystrokes("escape");
    run_frames(cx, Duration::from_secs(2));

    let kept = |view: &ReadingView, _: &App| {
        let unsent = view.comments.unsent().map(|it| (it.file, it.lines()));
        let read = view.read_in(1..view.files.len());
        (unsent.collect::<Vec<_>>(), view.dropped.len(), read)
    };
    let before = (place(&view, cx), view.read_with(cx, kept));
    assert!(before.0.0 > 0, "it went on to another file");
    assert_eq!((before.1.0.len(), before.1.1), (1, 1));
    assert!(before.1.2 > 0);
    let scrolled = view.read_with(cx, |view, _| view.scroll_top());

    view.update(cx, |view, cx| {
        let change = view.files[0].file.change.clone();
        let read = ReadFile {
            change,
            document: readable,
            failed: None,
        };
        view.replace_file(read, cx);
    });
    run_frames(cx, Duration::from_millis(400));
    assert_eq!((place(&view, cx), view.read_with(cx, kept)), before);
    view.read_with(cx, |view, _| {
        assert!(view.scroll_top() > scrolled, "the file has its lines above");
        assert!(view.files[0].body.no_lines().is_none());
        assert_eq!(view.read_in(0..1), 0);
    });
    assert!(asked.borrow().is_empty());
}

#[gpui::test]
fn a_failed_file_asks_to_be_read_again_and_then_shows_its_first_change(cx: &mut TestAppContext) {
    let (view, asked, cx) = page(Subject::Uncommitted, cx);
    let mut readable = None;
    let fail = |files: &mut Vec<ReadFile>| {
        readable = files[0].document.take();
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
    };
    load(&view, fail, cx);
    let again = cx.debug_bounds("button:Try again").unwrap();
    click(cx, again.center());
    let change = view.read_with(cx, |view, _| view.files[0].file.change.clone());
    assert!(
        matches!(asked.borrow().as_slice(), [ReadingEvent::ReadAgain(path)] if *path == change.path)
    );
    view.update(cx, |view, cx| {
        let read = ReadFile {
            change,
            document: readable,
            failed: None,
        };
        view.replace_file(read, cx);
    });
    run_frames(cx, Duration::from_millis(400));
    view.read_with(cx, |view, _| {
        assert_eq!((view.current, view.scroll_top()), (0, px(0.)));
        let first = view.lines.changes[0].rows.start;
        assert_eq!(view.picked_rows(), Some(first..=first));
    });
}
