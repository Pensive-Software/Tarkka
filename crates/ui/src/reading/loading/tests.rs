use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gpui::{App, Bounds, Entity, Pixels, Point, TestAppContext, VisualTestContext, size};
use model::{FileStatus, fixtures::reading};

use super::*;
use crate::{
    reading::{retry::Retry, tests::read_again},
    test_support::{click, init, px, run_frames, secondary},
};

type Told = Rc<RefCell<Vec<ReadingEvent>>>;

/// A page still reading its files, with what it says.
fn page(
    subject: Subject,
    cx: &mut TestAppContext,
) -> (Entity<ReadingView>, Told, &mut VisualTestContext) {
    init(cx);
    let (view, cx) =
        cx.add_window_view(|_, cx| ReadingView::still_reading(subject, cx).listed_beside());
    cx.simulate_resize(size(px(1000.), px(800.)));
    let told = Told::default();
    cx.update(|window, cx| {
        let told = told.clone();
        cx.subscribe(&view, move |_, event: &ReadingEvent, _| {
            told.borrow_mut().push(event.clone())
        })
        .detach();
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
    });
    (view, told, cx)
}

/// Finishes reading the everyday sample as uncommitted, after `change` has had it, and lets what
/// that starts settle.
fn load(
    view: &Entity<ReadingView>,
    change: impl FnOnce(&mut Vec<ReadFile>),
    cx: &mut VisualTestContext,
) {
    arrive(view, change, cx);
    run_frames(cx, Duration::from_millis(400));
}

fn arrive(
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
        view.arrived(files, cx);
    });
}

/// The files it was asked to stage or unstage.
fn toggled(told: &Told) -> Vec<PathBuf> {
    let told = told.borrow();
    let toggled = told.iter().filter_map(|event| match event {
        ReadingEvent::ToggleStaged(path) => Some(path.clone()),
        _ => None,
    });
    toggled.collect()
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

/// It never shows its top on the way, nor glides down from there.
#[gpui::test]
fn a_page_asked_for_a_file_while_it_reads_opens_there(cx: &mut TestAppContext) {
    let (view, told, cx) = page(Subject::Uncommitted, cx);
    let path = PathBuf::from("crates/ferry/tests/holds.rs");
    view.update(cx, |view, cx| view.go_to(path.clone(), cx));
    arrive(&view, |_| {}, cx);
    run_frames(cx, Duration::from_millis(50));
    let opened = view.read_with(cx, |view, _| view.scroll_top());
    run_frames(cx, Duration::from_millis(400));
    view.read_with(cx, |view, _| {
        assert_eq!(view.reading(), Some(path.as_path()));
        assert_eq!(view.scroll_top(), opened);
        let top = view.files[0].file.document.clone();
        let shown =
            |event: &_| matches!(event, ReadingEvent::Shown(it) if Some(it) == top.as_ref());
        assert!(!told.borrow().iter().any(shown));
    });
}

#[gpui::test]
fn a_file_asked_for_before_it_arrives_is_gone_to_once_it_does(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    let mut late = None;
    load(&view, |files| late = files.pop(), cx);
    let late = late.unwrap();
    let path = late.change.path.clone();
    let mut files: Vec<_> = view.read_with(cx, |view, _| {
        view.files.iter().map(|it| it.file.clone()).collect()
    });
    files.push(late);
    view.update(cx, |view, cx| {
        let readings = files.into_iter().map(|file| {
            let document = file.document.unwrap();
            let opened = Load::Ready(Opened::Document(document));
            (file.change, gpui::Task::ready(opened))
        });
        view.read(readings.collect(), cx);
        view.go_to(path.clone(), cx);
    });
    run_frames(cx, Duration::from_millis(400));
    assert_eq!(
        view.read_with(cx, |view, _| view.reading().map(ToOwned::to_owned)),
        Some(path)
    );
}

#[gpui::test]
fn a_file_is_gone_to_on_a_page_too_short_to_scroll(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    cx.simulate_resize(size(px(1000.), px(20_000.)));
    load(&view, |files| files.truncate(3), cx);
    let path = view.read_with(cx, |view, _| view.files[2].file.change.path.clone());
    view.update(cx, |view, cx| view.go_to(path, cx));
    run_frames(cx, Duration::from_millis(400));
    assert_eq!(view.read_with(cx, |view, _| view.current_file()), 2);
}

#[gpui::test]
fn s_stages_the_file_being_read(cx: &mut TestAppContext) {
    let (view, told, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    view.update_in(cx, |view, window, cx| view.go_to_file(2, window, cx));
    let reading = view.read_with(cx, |view, _| view.files[2].file.change.path.clone());
    cx.simulate_keystrokes("s");
    assert_eq!(toggled(&told), [reading]);
}

#[gpui::test]
fn s_does_nothing_in_a_commit_or_on_a_file_with_conflicts(cx: &mut TestAppContext) {
    let commit = Subject::Commit {
        sha: "a81be07".into(),
        title: "Hold boats for late trains".into(),
    };
    for (subject, status) in [
        (commit, FileStatus::Modified),
        (Subject::Uncommitted, FileStatus::Conflicted),
    ] {
        let (view, told, cx) = page(subject, cx);
        load(&view, |files| files[0].change.worktree = Some(status), cx);
        cx.simulate_keystrokes("s");
        assert!(toggled(&told).is_empty(), "{status:?}");
    }
}

#[gpui::test]
fn files_that_cannot_be_read_yet_are_stepped_to(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    let block = |files: &mut Vec<ReadFile>| {
        files.truncate(3);
        files[0].document = None;
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
        files[1].change.worktree = Some(FileStatus::Conflicted);
    };
    load(&view, block, cx);
    assert_eq!(view.read_with(cx, |view, _| view.current_file()), 0);
    cx.simulate_keystrokes("space");
    run_frames(cx, Duration::from_millis(400));
    assert_eq!(view.read_with(cx, |view, _| view.current_file()), 1);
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
    let (view, _, cx) = page(Subject::Uncommitted, cx);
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
    run_frames(cx, Duration::from_millis(400));

    let kept = |view: &ReadingView, _: &App| {
        let unsent = view.comments.unsent().map(|it| (it.file, it.lines()));
        (unsent.collect::<Vec<_>>(), view.dropped.len())
    };
    let before = (place(&view, cx), view.read_with(cx, kept));
    assert!(before.0.0 > 0, "it went on to another file");
    assert_eq!((before.1.0.len(), before.1.1), (1, 1));
    let scrolled = view.read_with(cx, |view, _| view.scroll_top());

    view.update(cx, |view, cx| read_again(view, 0, readable, cx));
    run_frames(cx, Duration::from_millis(400));
    assert_eq!((place(&view, cx), view.read_with(cx, kept)), before);
    view.read_with(cx, |view, _| {
        assert!(view.scroll_top() > scrolled, "the file has its lines above");
        assert!(view.files[0].body.no_lines().is_none());
    });
}

#[gpui::test]
fn a_failed_file_asks_to_be_read_again_and_then_shows_its_first_change(cx: &mut TestAppContext) {
    let (view, told, cx) = page(Subject::Uncommitted, cx);
    let mut readable = None;
    let fail = |files: &mut Vec<ReadFile>| {
        readable = files[0].document.take();
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
    };
    load(&view, fail, cx);
    let again = cx.debug_bounds("button:Try again").unwrap();
    click(cx, again.center());
    let again = told
        .borrow()
        .iter()
        .any(|it| matches!(it, ReadingEvent::ReadAgain));
    assert!(again);
    view.update(cx, |view, cx| read_again(view, 0, readable, cx));
    run_frames(cx, Duration::from_millis(400));
    view.read_with(cx, |view, _| {
        assert_eq!((view.current, view.scroll_top()), (0, px(0.)));
        let first = view.lines.changes[0].rows.start;
        assert_eq!(view.picked_rows(), Some(first..=first));
    });
}

#[gpui::test]
fn try_again_on_one_file_waits_for_an_answer_even_the_same_one(cx: &mut TestAppContext) {
    let (view, told, cx) = page(Subject::Uncommitted, cx);
    let fail = |files: &mut Vec<ReadFile>| {
        files[0].document = None;
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
    };
    load(&view, fail, cx);
    let again = cx.debug_bounds("button:Try again").unwrap().center();
    let asked = || {
        let told = told.borrow();
        let asks = told
            .iter()
            .filter(|it| matches!(it, ReadingEvent::ReadAgain));
        asks.count()
    };
    click(cx, again);
    click(cx, again);
    assert_eq!(asked(), 1);
    assert!(cx.debug_bounds("busy:Try again").is_none(), "not slow yet");
    run_frames(cx, SLOW * 2);
    assert!(cx.debug_bounds("busy:Try again").is_some());
    click(cx, again);
    assert_eq!(asked(), 1);

    load(&view, fail, cx);
    let failed = |view: &ReadingView, _: &App| matches!(view.retry, Retry::Failed { .. });
    assert!(view.read_with(cx, failed));
    click(cx, again);
    assert_eq!(asked(), 2);
}

/// Checks that the first file's title has room for its buttons and some of its name on a page
/// `width` wide.
fn assert_title_fits(view: &Entity<ReadingView>, width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(width), px(800.)));
    run_frames(cx, Duration::from_millis(100));
    let name = view.read_with(cx, |view, _| view.files[0].file.change.name());
    let title = cx.debug_bounds(format!("reading-file:{name}").leak());
    let title = title.unwrap();
    for button in ["icon-button:Edit file", "button:Stage"] {
        let drawn = cx.debug_bounds(button).unwrap();
        assert!(
            drawn.is_contained_within(&title),
            "{width} wide: {button} is at {drawn:?} in the title of {name} at {title:?}"
        );
    }
    let name = cx.debug_bounds(format!("file-name:{name}").leak()).unwrap();
    // The end of a name that's cut off fades out over 28.
    assert!(name.size.width > px(40.), "{width} wide: {name:?}");
}

#[gpui::test]
fn a_long_file_name_leaves_room_for_the_buttons_beside_it(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    let long = PathBuf::from(format!("src/{}.rs", "a_long_name_".repeat(12)));
    load(&view, |files| files[0].change.path = long, cx);
    for width in [1000., 385., 215.] {
        assert_title_fits(&view, width, cx);
    }
}

#[gpui::test]
fn trying_again_waits_as_opening_does(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    let fail = |files: &mut Vec<ReadFile>| {
        for file in files {
            file.document = None;
            file.failed = Some("fatal: unable to read 8c1f04e".into());
        }
    };
    load(&view, fail, cx);
    assert!(matches!(loading(&view, cx), Loading::Failed(_)));
    let change = cx.update(|_, cx| reading::everyday(cx).remove(0).change);
    view.update(cx, |view, cx| {
        view.read(vec![(change, std::future::pending())], cx)
    });
    assert_eq!(loading(&view, cx), Loading::Waiting);
    run_frames(cx, SLOW * 2);
    assert_eq!(loading(&view, cx), Loading::Slow);
}

#[gpui::test]
fn files_that_come_back_to_an_empty_page_have_their_first_change_picked(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |files| files.clear(), cx);
    load(&view, |_| {}, cx);
    view.read_with(cx, |view, _| {
        let first = view.lines.changes[0].rows.start;
        assert_eq!(view.picked_rows(), Some(first..=first));
    });
}

/// Writes a comment on the first change, and sees it drawn.
fn comment(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("c");
    cx.simulate_input("Hold it for how long?");
    cx.simulate_keystrokes(&secondary("enter"));
    run_frames(cx, Duration::from_millis(400));
    assert!(cx.debug_bounds("comment-card").is_some());
}

#[gpui::test]
fn a_comment_deleted_after_its_files_went_can_be_brought_back(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    comment(cx);
    load(&view, |files| files.clear(), cx);
    let ids = |view: &ReadingView, _: &App| {
        let unsent = view.comments.unsent().map(|comment| comment.id);
        unsent.collect::<Vec<_>>()
    };
    let before = view.read_with(cx, ids);
    view.update(cx, |view, cx| view.delete_comment(before[0], cx));
    run_frames(cx, Duration::from_millis(400));
    assert!(view.read_with(cx, ids).is_empty());
    let undo = cx.debug_bounds("toast-undo").expect("nothing to undo");
    click(cx, undo.center());
    assert_eq!(view.read_with(cx, ids), before);
}

#[gpui::test]
fn only_a_page_that_can_send_comments_says_that_one_is_not_sent(cx: &mut TestAppContext) {
    let title = String::from("Hold boats for late trains");
    let commit = Subject::Commit {
        sha: "a81be07".into(),
        title: title.clone(),
    };
    let pull_request = Subject::PullRequest { number: 418, title };
    for (subject, says) in [
        (pull_request, true),
        (commit, false),
        (Subject::Uncommitted, false),
    ] {
        let (view, _, cx) = page(subject.clone(), cx);
        load(&view, |_| {}, cx);
        comment(cx);
        assert_eq!(cx.debug_bounds("not-sent").is_some(), says, "{subject:?}");
    }
}

#[gpui::test]
fn page_keys_go_the_right_way_in_the_smallest_window_at_200_percent(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    comment(cx);
    // What a window of 720 by 480 leaves for the page beside the Changes panel.
    cx.simulate_resize(size(px(65.), px(160.)));
    for list_open in [false, true] {
        if list_open {
            view.update(cx, |view, cx| view.open_comments(false, cx));
        }
        let mut scrolled_after = |key: &str| {
            cx.simulate_keystrokes(key);
            run_frames(cx, Duration::from_millis(400));
            view.update(cx, |view, _| match list_open {
                true => -view.comment_list.shown_scroll().handle().offset().y,
                false => view.scroll_top(),
            })
        };
        let top = scrolled_after("home");
        let down = scrolled_after("pagedown");
        assert!(down > top, "with the list open: {list_open}");
        let end = scrolled_after("end");
        assert!(
            scrolled_after("pageup") < end,
            "with the list open: {list_open}"
        );
    }
}

/// How wide the page is beside the Changes panel at 200% zoom, in windows from 1280 wide to 960.
const ZOOMED: [f32; 3] = [305., 215., 185.];

fn drawn(part: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(part).unwrap_or_else(|| panic!("no {part}"))
}

/// Checks that all of `parts` is inside `around`, which cuts off what isn't.
fn assert_inside(parts: &[&'static str], around: Bounds<Pixels>, cx: &mut VisualTestContext) {
    for &part in parts {
        let part_drawn = drawn(part, cx);
        let cut = !part_drawn.is_contained_within(&around);
        assert!(!cut, "{part} is at {part_drawn:?}, not inside {around:?}");
    }
}

/// Checks that all of `parts` is on a page `width` wide and `height` tall.
fn assert_on_page(parts: &[&'static str], (width, height): (f32, f32), cx: &mut VisualTestContext) {
    let page = Bounds::new(Point::default(), size(px(width), px(height)));
    cx.simulate_resize(page.size);
    run_frames(cx, Duration::from_millis(400));
    assert_inside(parts, page, cx);
}

#[gpui::test]
fn the_step_bar_and_the_list_of_keys_stay_on_a_zoomed_page(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    cx.simulate_keystrokes("?");
    for width in ZOOMED {
        // As tall as in a window 800 tall.
        let parts = ["step-back", "step-next", "step-help", "key-list"];
        assert_on_page(&parts, (width, 320.), cx);
    }
    assert_on_page(&["step-count"], (215., 320.), cx);
}

#[gpui::test]
fn the_buttons_on_the_page_stay_on_it_when_zoomed(cx: &mut TestAppContext) {
    let (view, _, cx) = page(Subject::Uncommitted, cx);
    load(&view, |_| {}, cx);
    comment(cx);
    for width in ZOOMED {
        assert_on_page(&["comment-card"], (width, 800.), cx);
        let card = drawn("comment-card", cx);
        assert_inside(&["button:Edit", "button:Delete"], card, cx);
    }
    let id = view.read_with(cx, |view, _| view.comments.unsent().next().unwrap().id);
    view.update(cx, |view, cx| view.delete_comment(id, cx));
    let fail = |files: &mut Vec<ReadFile>| {
        files[0].document = None;
        files[0].failed = Some("fatal: unable to read 8c1f04e".into());
    };
    load(&view, fail, cx);
    for width in ZOOMED {
        assert_on_page(&["button:Try again", "toast"], (width, 800.), cx);
        let toast = drawn("toast", cx);
        assert_inside(&["toast-undo", "toast-close"], toast, cx);
        let title = drawn("toast:Deleted your comment", cx);
        let undo = drawn("toast-undo", cx);
        assert!(title.right() <= undo.left(), "{title:?} is under {undo:?}");
    }
}
