use std::time::Duration;

use gpui::{TestAppContext, VisualTestContext, size};
use model::fixtures::reading;

use super::*;
use crate::test_support::{init, px, run_frames};

type Page<'a> = (Entity<ReadingView>, &'a mut VisualTestContext);
type Sample = fn(&mut App) -> Vec<reading::ChangedFile>;

/// `sample` as a pull request.
fn page(sample: Sample, cx: &mut TestAppContext) -> Page<'_> {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let files = sample(cx).into_iter().map(|file| ReadFile {
            change: file.change,
            document: Some(file.document),
        });
        ReadingView::new("#418 Hold boats for late trains", files.collect(), cx)
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
    settle(cx);
    (view, cx)
}

fn settle(cx: &mut VisualTestContext) {
    run_frames(cx, Duration::from_millis(400));
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    settle(cx);
}

fn current(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, _| view.current)
}

#[gpui::test]
fn space_and_shift_space_go_through_the_same_changes(cx: &mut TestAppContext) {
    let (view, cx) = page(reading::everyday, cx);
    let mut there = vec![current(&view, cx)];
    for _ in 0..12 {
        press(cx, "space");
        there.push(current(&view, cx));
    }
    there.dedup();
    assert!(there.windows(2).all(|pair| pair[1] == pair[0] + 1));
    let files = view.read_with(cx, |view, _| view.current_file());
    assert!(files > 1, "it went on to other files");

    let mut back = vec![current(&view, cx)];
    for _ in 0..40 {
        press(cx, "shift-space");
        back.push(current(&view, cx));
    }
    back.dedup();
    back.reverse();
    assert_eq!(back, there);
    assert_eq!(view.read_with(cx, |view, _| view.scroll_top()), px(0.));
}

#[gpui::test]
fn the_list_shows_the_file_gone_to_when_that_opens_its_folder(cx: &mut TestAppContext) {
    for reduced in [false, true] {
        let (view, cx) = page(reading::sweeping, cx);
        cx.update(|_, cx| cx.set_reduce_motion(reduced));
        for file in [214, 500, 30] {
            view.update_in(cx, |view, window, cx| view.go_to_file(file, window, cx));
            settle(cx);
            let name = view.read_with(cx, |view, _| view.files[file].file.change.name());
            let list = cx.debug_bounds("reading-files").unwrap();
            let row = cx.debug_bounds(format!("nav-current:{name}").leak());
            let row = row.unwrap_or_else(|| panic!("{name} isn't in the list on screen"));
            assert!(
                row.top() >= list.top() + row.size.height && row.bottom() <= list.bottom(),
                "{name} is at {row:?} in a list at {list:?}"
            );
        }
    }
}

#[gpui::test]
fn the_highlight_slides_straight_from_where_it_was(cx: &mut TestAppContext) {
    for (sample, files) in [
        (reading::everyday as Sample, 1..12),
        (reading::sweeping, 38..48),
    ] {
        let (view, cx) = page(sample, cx);
        let guide = |cx: &mut VisualTestContext| cx.debug_bounds("nav-guide").unwrap().origin;
        for file in files.chain([3]) {
            let from = guide(cx);
            view.update_in(cx, |view, window, cx| view.go_to_file(file, window, cx));
            let mut path = vec![from];
            for _ in 0..24 {
                run_frames(cx, Duration::from_micros(8_333));
                path.push(guide(cx));
            }
            let to = guide(cx);
            for at in &path {
                let between = |at: Pixels, from: Pixels, to: Pixels| {
                    at >= from.min(to) - px(1.) && at <= from.max(to) + px(1.)
                };
                assert!(
                    between(at.x, from.x, to.x) && between(at.y, from.y, to.y),
                    "to file {file}, it left the way from {from:?} to {to:?}: {path:?}"
                );
            }
        }
    }
}

/// Where the change being read starts and ends, from the top of the page.
fn current_change(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> (Pixels, Pixels) {
    view.read_with(cx, |view, _| {
        let rows = &view.lines.changes[view.current].rows;
        let from_top = |y: Pixels| y - view.scroll_top();
        (
            from_top(view.geometry.top(rows.start)),
            from_top(view.geometry.bottom(rows.end - 1)),
        )
    })
}

#[gpui::test]
fn a_step_goes_to_a_change_that_opening_a_fold_pushed_down(cx: &mut TestAppContext) {
    let (view, cx) = page(reading::everyday, cx);
    // One whose first change is a page of unchanged lines down.
    let file = view.read_with(cx, |view, _| {
        let is_it = |file: &PageFile| file.file.change.name() == "crossing.rs";
        view.files.iter().position(is_it).unwrap()
    });
    view.update_in(cx, |view, window, cx| view.go_to_file(file, window, cx));
    settle(cx);
    let first = current(&view, cx);
    view.update(cx, |view, cx| view.reveal(file, 0..400, cx));
    settle(cx);
    cx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(px(900.), px(400.)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-10.))),
        ..Default::default()
    });
    settle(cx);
    assert_eq!(current(&view, cx), first);
    let (top, _) = current_change(&view, cx);
    let page = view.read_with(cx, |view, _| view.bounds.get().unwrap());
    assert!(
        top > page.size.height,
        "the fold pushed it off the page, to {top:?}"
    );

    press(cx, "space");
    assert_eq!(current(&view, cx), first, "the step skipped a change");
    let (top, _) = current_change(&view, cx);
    assert!(top > px(0.) && top < px(400.), "it's at {top:?}");
    press(cx, "space");
    assert_eq!(current(&view, cx), first + 1);
}

#[gpui::test]
fn steps_faster_than_the_page_glides_each_go_on(cx: &mut TestAppContext) {
    let (view, cx) = page(reading::everyday, cx);
    let slowly: Vec<_> = (0..8)
        .map(|_| {
            press(cx, "space");
            (
                current(&view, cx),
                view.read_with(cx, |view, _| view.scroll_top()),
            )
        })
        .collect();
    let (view, cx) = page(reading::everyday, cx);
    for _ in 0..8 {
        cx.simulate_keystrokes("space");
        run_frames(cx, Duration::from_millis(20));
    }
    settle(cx);
    let there = (
        current(&view, cx),
        view.read_with(cx, |view, _| view.scroll_top()),
    );
    assert_eq!(there, slowly[7]);
}

#[gpui::test]
fn a_line_taller_than_the_page_counts_as_read_once_its_end_shows(cx: &mut TestAppContext) {
    // Just too tall to show whole under a line already read, and far taller than the page.
    for tall in [800., 5000.] {
        let (view, cx) = page(reading::everyday, cx);
        view.update(cx, |view, cx| {
            let changed = view.lines.changes[0].rows.start;
            let heights = (0..view.geometry.rows()).map(|row| match row == changed {
                true => px(tall),
                false => view.geometry.bottom(row) - view.geometry.top(row),
            });
            view.geometry = Geometry::new(heights);
            cx.notify();
        });
        let is_read = |view: &ReadingView, _: &App| view.progress.is_read(0, &view.lines);
        assert!(!view.read_with(cx, is_read), "it counted too early");
        for _ in 0..40 {
            if view.read_with(cx, |view, _| view.current_file()) > 0 {
                break;
            }
            press(cx, "space");
        }
        assert!(
            view.read_with(cx, is_read),
            "a line {tall} tall wasn't read"
        );
    }
}
