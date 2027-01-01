use std::sync::Arc;

use gpui::{
    Entity, InputEvent, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point,
};
use model::fixtures::{FakeGit, TARKKA_ROOT, reading, trusting};
use settings::Scope;

use super::*;
use crate::{
    blame::BLAME,
    reading::{
        Drag, StepForward,
        tests::{before_next_frame, settle},
    },
    sign_in::SignIn,
    test_support::{init, px, run_frames},
};

/// The everyday pull request, with blame on.
fn page(cx: &mut TestAppContext) -> (Entity<ReadingView>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| {
        BLAME.set(true, cx);
        let git = Arc::new(FakeGit::default());
        let (pull, _, forge) = reading::everyday_on_forge(&git, |_| {}, cx);
        let projects = cx.new(|_| trusting(git));
        let sign_in = cx.new(|_| SignIn::unanswered());
        let worktree = || TARKKA_ROOT.into();
        ReadingView::pull_request(pull, forge, worktree(), projects, sign_in, cx).blames(
            worktree(),
            Scope::Everywhere,
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    settle(cx);
    view.update_in(cx, |view, window, cx| view.go_to_file(0, window, cx));
    settle(cx);
    (view, cx)
}

/// Whether each file's blame was asked for.
fn asked(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Vec<bool> {
    view.read_with(cx, |view, cx| {
        let documents = view.files.iter().filter_map(|it| it.file.document.as_ref());
        documents.map(|it| it.read(cx).wants_blame()).collect()
    })
}

#[gpui::test]
fn only_files_the_page_stops_at_are_read(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let first = asked(&view, cx);
    assert!(first[0]);
    assert!(!first[first.len() / 2..].contains(&true));

    cx.simulate_keystrokes("end");
    settle(cx);
    let after = asked(&view, cx);
    assert!(after.last().unwrap());
    assert!(after.contains(&false), "the ones it passed");
}

#[gpui::test]
fn a_trackpad_reads_no_file_until_the_page_rests(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let before = asked(&view, cx);
    let end = view.read_with(cx, |view, _| view.scroll_top()) + px(12_000.);
    while view.read_with(cx, |view, _| view.scroll_top()) < end {
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(700.), px(450.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-300.))),
            ..Default::default()
        });
        run_frames(cx, Duration::from_millis(16));
        assert_eq!(asked(&view, cx), before);
    }
    settle(cx);
    let after = asked(&view, cx);
    let last = after.iter().rposition(|asked| *asked).unwrap();
    assert!(after[..last].contains(&false), "the ones it passed");
    assert!(last > before.iter().rposition(|asked| *asked).unwrap());
}

#[gpui::test]
fn every_line_on_screen_has_blame_once_the_page_rests(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let check = |after: &str, cx: &mut VisualTestContext| {
        settle(cx);
        view.read_with(cx, |view, _| {
            let top = view.scroll_top().max(Pixels::ZERO);
            let bottom = top + view.bounds.get().unwrap().size.height;
            let shown = view.geometry.row_at(top)..=view.geometry.row_at(bottom);
            let mut lines = shown.filter(|&row| view.lines.rows[row].line().is_some());
            let bare = lines.find(|&row| view.beside(row).is_none());
            assert_eq!(bare, None, "after {after}");
        });
    };
    check("opening", cx);

    // One that fits on screen, and the one below it.
    let (short, late) = (10, 11);
    let files = view.read_with(cx, |view, _| {
        let files = view.files.iter().map(|it| it.file.clone());
        files.collect::<Vec<_>>()
    });
    let others = [&files[..late], &files[late + 1..]].concat();
    view.update_in(cx, |view, window, cx| {
        view.set_files(others, cx);
        view.go_to_file(short, window, cx);
    });
    check("a file going away", cx);
    assert!(!view.read_with(cx, |_, cx| {
        files[late]
            .document
            .as_ref()
            .unwrap()
            .read(cx)
            .wants_blame()
    }));
    view.update(cx, |view, cx| view.set_files(files, cx));
    check("a file coming late", cx);
    assert!(asked(&view, cx)[late]);

    view.update_in(cx, |view, window, cx| view.go_to_file(0, window, cx));
    for change in 0..view.read_with(cx, |view, _| view.lines.changes.len()) {
        view.update_in(cx, |view, window, cx| {
            view.step_forward(&StepForward, window, cx)
        });
        check(&format!("step {change}"), cx);
        cx.simulate_keystrokes("c");
        check(&format!("a comment on change {change}"), cx);
        cx.simulate_keystrokes("escape");
        check(&format!("closing it on change {change}"), cx);
    }
}

#[gpui::test]
fn lines_the_pull_request_adds_say_who_and_when_too(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    view.read_with(cx, |view, cx| {
        let added = view.lines.changes[0].rows.clone();
        for row in added {
            let (beside, document) = view.beside(row).unwrap();
            assert!(document.read(cx).line_commit(beside.line).is_some());
        }
    });
}

#[gpui::test]
fn only_the_number_after_the_column_comments_on_its_line(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let row = view.read_with(cx, |view, _| view.lines.changes[0].rows.start);
    let line = cx
        .debug_bounds(&*format!("reading-row:{row}").leak())
        .unwrap();
    let press = |x: f32, cx: &mut VisualTestContext| {
        let at: Point<Pixels> = line.origin + point(px(x), px(8.));
        cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::default());
        view.read_with(cx, |view, _| view.drag)
    };
    assert!(press(20., cx) == Some(Drag::Pick));
    assert!(press(80., cx) == Some(Drag::Comment));
}

#[gpui::test]
fn the_pointer_can_reach_the_column_of_a_line_that_just_left_the_page(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let last = view.read_with(cx, |view, _| view.files.len() - 1);
    view.update_in(cx, |view, window, cx| view.go_to_file(last, window, cx));
    settle(cx);
    let row = view.read_with(cx, |view, _| {
        let first = view.lines.changes_in(last).start;
        view.lines.changes[first].rows.start
    });
    let line = cx
        .debug_bounds(&*format!("reading-row:{row}").leak())
        .unwrap();
    let onto = gpui::MouseMoveEvent {
        position: line.origin + point(px(20.), px(8.)),
        ..Default::default()
    };
    let only_the_first = |view: &mut ReadingView, cx: &mut Context<ReadingView>| {
        view.set_files(vec![view.files[0].file.clone()], cx)
    };
    before_next_frame(&view, only_the_first, onto.to_platform_input(), cx);
}
