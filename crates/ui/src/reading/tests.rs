use std::time::Duration;

use components::LineKind;
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext, point, size};
use model::{DiffLine, ReviewComment, ReviewPlace, UNDO_FOR, fixtures::reading};

use super::*;
use crate::test_support::{click, init, px, run_frames, secondary};

type Page<'a> = (Entity<ReadingView>, &'a mut VisualTestContext);
type Sample = fn(&mut App) -> (Vec<reading::ChangedFile>, Vec<ReviewThread>);

/// The everyday sample as a pull request, with every thread on it, in a window `width` wide.
fn page(width: f32, cx: &mut TestAppContext) -> Page<'_> {
    page_of(
        |cx| {
            let files = reading::everyday(cx);
            let threads = reading::everyday_threads(&files, cx);
            (files, threads)
        },
        width,
        cx,
    )
}

fn page_of(sample: Sample, width: f32, cx: &mut TestAppContext) -> Page<'_> {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let (files, threads) = sample(cx);
        let files = files.into_iter().map(|file| ReadFile {
            change: file.change,
            document: Some(file.document),
            failed: None,
        });
        let subject = Subject::PullRequest {
            number: 418,
            title: "Hold boats for late trains".into(),
        };
        ReadingView::new(subject, files.collect(), threads, cx)
    });
    cx.simulate_resize(size(px(width), px(900.)));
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

fn chosen(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Option<CommentId> {
    view.read_with(cx, |view, _| view.comment_list.chosen())
}

/// What each comment that isn't sent says, and the lines it's on.
fn unsent(
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
) -> Vec<(String, Option<(DiffLine, DiffLine)>)> {
    view.read_with(cx, |view, _| {
        view.comments
            .unsent()
            .map(|comment| (comment.thread.comments[0].text.clone(), comment.lines()))
            .collect()
    })
}

/// Shows the files as if they were read again, and `file` came as `document` or else failed.
pub(super) fn read_again(
    view: &mut ReadingView,
    file: usize,
    document: Option<Entity<model::Document>>,
    cx: &mut Context<ReadingView>,
) {
    let mut files: Vec<_> = view.files.iter().map(|it| it.file.clone()).collect();
    let failed = document.is_none();
    files[file].failed = failed.then(|| "fatal: unable to read 8c1f04e".into());
    files[file].document = document;
    view.arrived(files, cx);
}

#[gpui::test]
fn space_and_shift_space_go_through_the_same_changes(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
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
fn steps_before_the_next_frame_go_by_where_the_rows_are_now(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    view.update_in(cx, |view, window, cx| {
        view.write_comment(&WriteComment, window, cx);
        view.type_comment("One\nTwo\nThree", cx);
        view.add_comment(&AddComment, window, cx);
        for _ in 0..3 {
            view.step_forward(&StepForward, window, cx);
        }
        assert_eq!(view.current, 3);
        let last = view.lines.changes.len() - 1;
        view.delete_comment(0, cx);
        view.go_to_change(last, window, cx);
        assert_eq!(view.current, last);
    });
    settle(cx);
}

/// The row a comment is in and the card drawn in it, as tall as each is.
fn row_and_card(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> (Pixels, Pixels) {
    let card = cx.debug_bounds("comment-card").unwrap().size.height;
    let row = view.read_with(cx, |view, _| {
        let is_card = |row: &lines::PageRow| matches!(row.kind, lines::RowKind::Comment(_));
        let row = view.lines.rows.iter().position(is_card).unwrap();
        view.geometry.bottom(row) - view.geometry.top(row)
    });
    (row, card)
}

#[gpui::test]
fn a_comments_row_is_as_tall_as_its_card(cx: &mut TestAppContext) {
    for width in [720., 1000., 1400.] {
        let (view, cx) = page(width, cx);
        let id = view.update(cx, |view, cx| {
            // Only one, on the first line, so the card that's drawn is its card.
            view.comments = Comments::default();
            let said = |words: usize| ReviewComment {
                author: "mira".into(),
                text: "One of them moving would be easy to miss. ".repeat(words),
            };
            let thread = ReviewThread {
                path: view.files[0].file.change.path.clone(),
                place: ReviewPlace::Lines {
                    first: DiffLine::New(2),
                    last: DiffLine::New(2),
                },
                comments: vec![said(9), said(1), said(4)],
                resolved: false,
            };
            view.comments.add_thread(Some(0), thread);
            view.lay_out();
            cx.notify();
            view.comments.unresolved().next().unwrap().id
        });
        settle(cx);
        let (closed_row, closed_card) = row_and_card(&view, cx);
        view.update(cx, |view, cx| view.toggle_thread(id, cx));
        settle(cx);
        let (row, card) = row_and_card(&view, cx);
        assert!(card > closed_card * 3., "it opened");
        let around = closed_row - closed_card;
        assert!(
            (row - card - around).abs() < px(1.),
            "{width} wide: a row {row:?} tall for a card {card:?} tall, with {around:?} around it"
        );
    }
}

/// Checks that each of `buttons` is drawn, and all of it inside the element `around` them.
fn assert_inside(around: &'static str, buttons: &[&str], cx: &mut VisualTestContext) {
    let space = cx.debug_bounds(around).unwrap();
    for name in buttons {
        let button = cx.debug_bounds(format!("button:{name}").leak()).unwrap();
        assert!(
            button.is_contained_within(&space),
            "{name} is at {button:?} in {around} at {space:?}"
        );
    }
}

#[gpui::test]
fn the_comments_lists_buttons_stay_inside_it_however_narrow_the_page(cx: &mut TestAppContext) {
    for width in [560., 720., 1400.] {
        let (view, cx) = page(width, cx);
        press(cx, "space c");
        cx.simulate_input("Say which train.");
        press(cx, &secondary("enter"));
        view.update(cx, |view, cx| view.open_comments(false, cx));
        settle(cx);
        press(cx, "space");
        let buttons = ["Copy this as prompt", "Go to line", "Edit", "Delete"];
        assert_inside("comment-open", &buttons, cx);
        let buttons = ["Send 1 to #418", "Copy 1 as prompt", "Show prompt"];
        assert_inside("comments", &buttons, cx);
    }
}

#[gpui::test]
fn a_narrow_page_makes_room_for_the_buttons_that_wrap_where_a_comment_is_written(
    cx: &mut TestAppContext,
) {
    let (view, cx) = page(1400., cx);
    press(cx, "space c");
    let heights = |cx: &mut VisualTestContext| {
        let buttons = ["Add line above", "Add line below", "Cancel", "Add comment"];
        assert_inside("comment-box", &buttons, cx);
        let form = cx.debug_bounds("comment-box").unwrap().size.height;
        let row = view.read_with(cx, |view, _| {
            let is_box = |row: &lines::PageRow| row.kind == lines::RowKind::Writing;
            let row = view.lines.rows.iter().position(is_box).unwrap();
            view.geometry.bottom(row) - view.geometry.top(row)
        });
        (row, form)
    };
    let (row, form) = heights(cx);
    cx.simulate_resize(size(px(560.), px(900.)));
    settle(cx);
    let (narrow_row, narrow_form) = heights(cx);
    assert!(narrow_form > form, "its buttons wrapped");
    assert_eq!(narrow_row - narrow_form, row - form);
}

#[gpui::test]
fn the_rest_of_a_long_comment_shows_and_hides_without_closing_it(cx: &mut TestAppContext) {
    let (view, cx) = page(1000., cx);
    view.update(cx, |view, cx| {
        view.comments = Comments::default();
        let long = "One of them moving would be easy to miss.\n\n".repeat(20);
        let thread = ReviewThread {
            path: view.files[0].file.change.path.clone(),
            place: ReviewPlace::Lines {
                first: DiffLine::New(2),
                last: DiffLine::New(2),
            },
            comments: vec![ReviewComment {
                author: "mira".into(),
                text: long,
            }],
            resolved: false,
        };
        view.comments.add_thread(Some(0), thread);
        view.lay_out();
        view.toggle_thread(0, cx);
    });
    settle(cx);
    let click_more = |cx: &mut VisualTestContext| {
        let line = cx.debug_bounds("more-line").expect("it shows");
        click(cx, line.center());
        settle(cx);
    };
    let folded = row_and_card(&view, cx);
    click_more(cx);
    let whole = row_and_card(&view, cx);
    assert!(whole.1 > folded.1 + px(200.), "{whole:?} from {folded:?}");
    // The rows under it made room for all of it.
    assert_eq!(whole.0 - whole.1, folded.0 - folded.1);
    click_more(cx);
    assert_eq!(row_and_card(&view, cx), folded);
}

/// The first line of the only suggestion on the page, if it's one that's taken out.
fn taken_out(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Option<(usize, String)> {
    view.read_with(cx, |view, _| {
        let mut looks = view
            .comments
            .unresolved()
            .flat_map(|comment| &comment.written)
            .flat_map(|written| written.look.iter());
        let line = looks.find_map(|look| look.lines.first())?;
        assert_eq!(line.kind, LineKind::Removed);
        Some((line.number?, line.text.to_string()))
    })
}

#[gpui::test]
fn a_suggestion_is_compared_with_its_lines_once_they_load_and_when_they_change(
    cx: &mut TestAppContext,
) {
    let (view, cx) = page(1000., cx);
    let (id, file, line) = view.read_with(cx, |view, _| {
        let mut comments = view.comments.unresolved();
        let is_suggestion = |comment: &&comments::Comment| {
            let mut codes = comment.written.iter().flat_map(|text| &text.document.code);
            codes.any(|code| code.is_suggestion())
        };
        let comment = comments.find(is_suggestion).unwrap();
        let Some((DiffLine::New(line), _)) = comment.lines() else {
            panic!("it's on a line of the new file");
        };
        (comment.id, comment.file.unwrap(), line)
    });
    let height = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.card_heights.get(id).unwrap())
    };
    view.update(cx, |view, cx| view.toggle_thread(id, cx));
    settle(cx);
    let whole = height(cx);
    let document = view.read_with(cx, |view, _| view.files[file].file.document.clone());
    let document = document.unwrap();
    let text = document.read_with(cx, |document, _| document.text().line(line).to_string());
    let expected = Some((line + 1, text.trim_end().to_string()));
    assert_eq!(taken_out(&view, cx), expected);

    let load = |document: Option<Entity<model::Document>>, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| read_again(view, file, document, cx));
        settle(cx);
    };
    load(None, cx);
    assert_eq!(taken_out(&view, cx), None);
    load(Some(document.clone()), cx);
    assert_eq!(taken_out(&view, cx), expected);
    assert_eq!(height(cx), whole);

    // Another file's text stands in for this one changing, since a commit's can't.
    let other = view.read_with(cx, |view, cx| {
        let mut others = view
            .files
            .iter()
            .filter_map(|file| file.file.document.clone());
        let differs = |other: &Entity<model::Document>| {
            let other = other.read(cx);
            line + 1 < other.line_count() && other.text().line(line) != text
        };
        others.find(differs).unwrap()
    });
    let changed = other.read_with(cx, |other, _| other.text().line(line).to_string());
    load(Some(other), cx);
    let changed = changed.trim_end().to_string();
    assert_eq!(taken_out(&view, cx), Some((line + 1, changed)));
}

#[gpui::test]
fn picking_lines_and_commenting_on_them_with_the_keys(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    press(cx, "down shift-down shift-down c");
    cx.simulate_input("Say which c this is? x");
    press(cx, "enter");
    cx.simulate_input("Please");
    press(cx, &secondary("enter"));
    let lines = (DiffLine::New(2), DiffLine::New(4));
    let written = "Say which c this is? x\nPlease".to_string();
    assert_eq!(unsent(&view, cx), [(written, Some(lines))]);

    // One that's given up on isn't kept, and the keys are the page's again.
    press(cx, "c");
    cx.simulate_input("Never mind");
    press(cx, "escape");
    assert_eq!(unsent(&view, cx).len(), 1);
    let before = current(&view, cx);
    press(cx, "space");
    assert_eq!(current(&view, cx), before + 1);
}

#[gpui::test]
fn the_list_of_comments_goes_by_the_same_keys(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    press(cx, "space space");
    let before = view.read_with(cx, |view, _| (view.current, view.scroll_top()));
    view.update_in(cx, ReadingView::toggle_comments);
    settle(cx);

    press(cx, "space");
    let first = chosen(&view, cx).unwrap();
    press(cx, "space");
    assert_ne!(chosen(&view, cx), Some(first));
    press(cx, "shift-space");
    assert_eq!(chosen(&view, cx), Some(first));

    let included = |view: &ReadingView, _: &App| view.comments.get(first).unwrap().included;
    press(cx, "x");
    assert!(!view.read_with(cx, included));
    press(cx, "x");
    assert!(view.read_with(cx, included));

    press(cx, "escape");
    let after = view.read_with(cx, |view, _| (view.current, view.scroll_top()));
    assert_eq!(after, before);

    view.update_in(cx, ReadingView::toggle_comments);
    press(cx, "space enter");
    view.read_with(cx, |view, _| {
        assert!(!view.comment_list.is_open());
        let comment = view.comments.get(first).unwrap();
        let picked = view
            .pick
            .and_then(|pick| Some((pick.file, view.pick_lines(pick)?)));
        assert_eq!(picked, comment.file.zip(comment.lines()));
    });
}

#[gpui::test]
fn the_list_shows_the_file_gone_to_when_that_opens_its_folder(cx: &mut TestAppContext) {
    for reduced in [false, true] {
        let (view, cx) = page_of(|cx| (reading::sweeping(cx), Vec::new()), 1400., cx);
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
    let everyday: Sample = |cx| (reading::everyday(cx), Vec::new());
    let sweeping: Sample = |cx| (reading::sweeping(cx), Vec::new());
    for (sample, files) in [(everyday, 1..12), (sweeping, 38..48)] {
        let (view, cx) = page_of(sample, 1400., cx);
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
    let (view, cx) = page(1400., cx);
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
        position: point(px(900.), px(400.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-10.))),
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
    let (view, cx) = page(1400., cx);
    let slowly: Vec<_> = (0..8)
        .map(|_| {
            press(cx, "space");
            (
                current(&view, cx),
                view.read_with(cx, |view, _| view.scroll_top()),
            )
        })
        .collect();
    let (view, cx) = page(1400., cx);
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

/// Starts a comment on lines 3 to 5 of the first file, and says which those are.
fn draft(cx: &mut VisualTestContext) -> (DiffLine, DiffLine) {
    press(cx, "down shift-down shift-down c");
    cx.simulate_input("Which one is this?");
    (DiffLine::New(2), DiffLine::New(4))
}

fn add_draft(view: &Entity<ReadingView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.add_comment(&AddComment, window, cx)
    });
    settle(cx);
}

#[gpui::test]
fn a_draft_stays_on_its_lines_while_the_list_goes_to_others(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = draft(cx);
    view.update_in(cx, ReadingView::toggle_comments);
    press(cx, "space space enter");
    assert!(!view.read_with(cx, |view, _| view.comment_list.is_open()));
    add_draft(&view, cx);
    let written = ("Which one is this?".to_string(), Some(lines));
    assert_eq!(unsent(&view, cx), [written]);
}

#[gpui::test]
fn escape_closes_the_list_before_the_draft_under_it(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    draft(cx);
    view.update_in(cx, ReadingView::toggle_comments);
    press(cx, "space escape");
    assert!(!view.read_with(cx, |view, _| view.comment_list.is_open()));
    // The key that starts a comment goes back to the one that's started.
    press(cx, "c");
    cx.simulate_input(" Say so");
    add_draft(&view, cx);
    assert_eq!(unsent(&view, cx)[0].0, "Which one is this? Say so");
}

#[gpui::test]
fn escape_leaves_the_search_before_the_draft_on_the_page(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    draft(cx);
    press(cx, &secondary("p"));
    cx.simulate_input("hold");
    press(cx, "escape");
    assert!(!view.read_with(cx, |view, cx| view.is_finding(cx)));
    add_draft(&view, cx);
    assert_eq!(unsent(&view, cx)[0].0, "Which one is this?");
}

#[gpui::test]
fn a_draft_stays_on_its_lines_while_the_keys_move_on_the_page(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = draft(cx);
    view.update_in(cx, |view, window, cx| view.go_to_file(3, window, cx));
    press(cx, "down down shift-down");
    add_draft(&view, cx);
    let written = ("Which one is this?".to_string(), Some(lines));
    assert_eq!(unsent(&view, cx), [written]);
}

/// What's typed where a comment is being written, and the lines that's on.
fn written(
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
) -> Option<(String, (DiffLine, DiffLine))> {
    view.read_with(cx, |view, cx| view.written(cx))
}

fn click_undo(cx: &mut VisualTestContext) {
    let undo = cx.debug_bounds("toast-undo").expect("nothing to undo");
    click(cx, undo.center());
    settle(cx);
}

#[gpui::test]
fn undo_opens_a_discarded_draft_on_its_lines(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = draft(cx);
    let typed = Some(("Which one is this?".to_string(), lines));
    press(cx, "escape");
    assert_eq!(written(&view, cx), None);
    press(cx, "space space space");
    click_undo(cx);
    assert_eq!(written(&view, cx), typed);
    assert_eq!(cx.debug_bounds("toast-undo"), None);

    // The keys do the same, and it's ready to type in.
    press(cx, "escape");
    press(cx, &secondary("z"));
    cx.simulate_input(" The second?");
    add_draft(&view, cx);
    let text = "Which one is this? The second?".to_string();
    assert_eq!(unsent(&view, cx), [(text, Some(lines))]);
}

#[gpui::test]
fn undo_brings_back_a_changed_comment_and_a_deleted_one(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = draft(cx);
    add_draft(&view, cx);
    let before = unsent(&view, cx);
    let id = view.read_with(cx, |view, _| view.comments.unsent().next().unwrap().id);
    view.update_in(cx, |view, window, cx| view.edit_comment(id, window, cx));
    cx.simulate_input(" Or that?");
    press(cx, "escape");
    assert_eq!(unsent(&view, cx), before, "the comment lost what it said");
    press(cx, &secondary("z"));
    let changed = "Which one is this? Or that?".to_string();
    assert_eq!(written(&view, cx), Some((changed.clone(), lines)));
    assert_eq!(unsent(&view, cx), [], "it's there twice");
    add_draft(&view, cx);
    let changed = [(changed, Some(lines))];
    assert_eq!(unsent(&view, cx), changed);

    let id = view.read_with(cx, |view, _| view.comments.unsent().next().unwrap().id);
    view.update(cx, |view, cx| {
        view.comments.get_mut(id).unwrap().included = false;
        view.delete_comment(id, cx);
    });
    settle(cx);
    assert_eq!(unsent(&view, cx), []);
    press(cx, &secondary("z"));
    assert_eq!(unsent(&view, cx), changed);
    let included = view.read_with(cx, |view, _| view.comments.get(id).unwrap().included);
    assert!(!included, "it was ticked again");
}

#[gpui::test]
fn giving_up_on_nothing_offers_nothing_back(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    press(cx, "c escape");
    assert_eq!(cx.debug_bounds("toast"), None);
    press(cx, "c space escape");
    assert_eq!(cx.debug_bounds("toast"), None);

    draft(cx);
    add_draft(&view, cx);
    let id = view.read_with(cx, |view, _| view.comments.unsent().next().unwrap().id);
    view.update_in(cx, |view, window, cx| view.edit_comment(id, window, cx));
    press(cx, "escape");
    assert_eq!(cx.debug_bounds("toast"), None);
    assert_eq!(unsent(&view, cx).len(), 1);
}

#[gpui::test]
fn each_dropped_comment_has_its_own_time(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let left = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.dropped.len());
    let drop = |text: &str, cx: &mut VisualTestContext| {
        press(cx, "c");
        cx.simulate_input(text);
        press(cx, "escape");
    };
    drop("First", cx);
    run_frames(cx, UNDO_FOR / 2);
    drop("Second", cx);
    assert_eq!(left(cx), 2);
    run_frames(cx, UNDO_FOR / 2);
    assert_eq!(left(cx), 1);

    // One that's being written makes way for the one brought back, and is offered back itself.
    press(cx, "c");
    cx.simulate_input("Third");
    click_undo(cx);
    let text = |cx: &mut VisualTestContext| written(&view, cx).unwrap().0;
    assert_eq!(text(cx), "Second");
    click_undo(cx);
    assert_eq!(text(cx), "Third");

    // The pointer on it keeps it from running out.
    let toast = cx.debug_bounds("toast").unwrap();
    cx.simulate_mouse_move(toast.center(), None, Modifiers::default());
    run_frames(cx, UNDO_FOR * 2);
    assert_eq!(left(cx), 1);
    cx.simulate_mouse_move(point(px(900.), px(300.)), None, Modifiers::default());
    run_frames(cx, UNDO_FOR);
    assert_eq!(left(cx), 0);
}

/// The middle of the number beside `line` of `file`.
fn number(
    file: usize,
    line: DiffLine,
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    let row = view.read_with(cx, |view, _| view.lines.row_of(file, line).unwrap());
    let bounds = cx.debug_bounds(&*format!("reading-row:{row}").leak());
    bounds.expect("the line isn't on screen").origin + point(px(20.), px(8.))
}

/// The first and last of the lines that are picked.
fn picked(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Option<(DiffLine, DiffLine)> {
    view.read_with(cx, |view, _| view.pick_lines(view.pick?))
}

#[gpui::test]
fn shift_clicking_numbers_only_picks_lines(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = |from, to| Some((DiffLine::New(from), DiffLine::New(to)));
    let click = |line, modifiers, cx: &mut VisualTestContext| {
        let at = number(0, DiffLine::New(line), &view, cx);
        cx.simulate_click(at, modifiers);
        settle(cx);
    };

    // The first picks its own line, not everything from the one the page started on.
    click(3, Modifiers::shift(), cx);
    assert_eq!(picked(&view, cx), lines(3, 3));
    assert_eq!(written(&view, cx), None);
    click(5, Modifiers::shift(), cx);
    assert_eq!(picked(&view, cx), lines(3, 5));
    assert_eq!(written(&view, cx), None);
    // Back over the first line, which it still goes from.
    click(2, Modifiers::shift(), cx);
    assert_eq!(picked(&view, cx), lines(2, 3));
    assert_eq!(written(&view, cx), None);

    // A plain click on one of them comments on them all.
    click(2, Modifiers::default(), cx);
    let written = written(&view, cx).map(|(_, lines)| lines);
    assert_eq!(written, lines(2, 3));
}

#[gpui::test]
fn a_drag_over_numbers_comments_unless_shift_is_held(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let lines = (DiffLine::New(3), DiffLine::New(5));
    let drag = |modifiers, cx: &mut VisualTestContext| {
        let from = number(0, lines.0, &view, cx);
        let to = number(0, lines.1, &view, cx);
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        cx.simulate_mouse_move(to, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
        settle(cx);
    };
    drag(Modifiers::shift(), cx);
    assert_eq!(picked(&view, cx), Some(lines));
    assert_eq!(written(&view, cx), None);

    let elsewhere = number(0, DiffLine::New(2), &view, cx) + point(px(200.), px(0.));
    click(cx, elsewhere);
    drag(Modifiers::default(), cx);
    assert_eq!(written(&view, cx).map(|(_, lines)| lines), Some(lines));
}

#[gpui::test]
fn a_shift_click_gives_a_draft_more_lines(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    draft(cx);
    let text = "Which one is this?".to_string();
    let last = number(0, DiffLine::New(5), &view, cx);
    cx.simulate_click(last, Modifiers::shift());
    settle(cx);
    let grown = Some((text, (DiffLine::New(2), DiffLine::New(5))));
    assert_eq!(written(&view, cx), grown);

    // Not one in another file, away from the lines it's about.
    let other = view.read_with(cx, |view, _| {
        let mut rows = view.lines.rows_of(1);
        rows.find_map(|row| view.lines.rows[row].line()).unwrap()
    });
    let other = number(1, other, &view, cx);
    cx.simulate_click(other, Modifiers::shift());
    settle(cx);
    assert_eq!(written(&view, cx), grown);
}

fn scrolled(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |view, _| view.scroll_top())
}

#[gpui::test]
fn page_keys_and_home_and_end_scroll_the_page(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let band = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| view.band_ahead(window, cx).unwrap())
    };
    let before = band(cx);
    press(cx, "pagedown");
    let after = band(cx);
    assert!(after.scroll > px(0.));
    assert!(after.top < before.bottom, "it skipped some lines");
    press(cx, "pageup");
    assert_eq!(scrolled(&view, cx), px(0.));

    // Two in a row go on from where the first was headed.
    cx.simulate_keystrokes("pagedown pagedown");
    settle(cx);
    assert_eq!(scrolled(&view, cx), after.scroll * 2.);

    press(cx, "end");
    let last = view.read_with(cx, |view, _| view.geometry.height());
    assert_eq!(band(cx).bottom, last);
    assert!(
        current(&view, cx) > 0,
        "the change being read didn't follow"
    );
    press(cx, "pagedown");
    assert_eq!(band(cx).bottom, last);
    press(cx, "home");
    assert_eq!((scrolled(&view, cx), current(&view, cx)), (px(0.), 0));
}

#[gpui::test]
fn page_keys_scroll_the_list_of_comments_while_it_is_open(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    press(cx, "pagedown");
    let page = scrolled(&view, cx);
    view.update_in(cx, |view, _, cx| view.open_comments(true, cx));
    settle(cx);
    let listed = |cx: &mut VisualTestContext| {
        view.update(cx, |view, _| view.comment_list.shown_scroll().headed())
    };
    assert_eq!(listed(cx), px(0.));
    press(cx, "end");
    assert!(listed(cx) < px(0.));
    press(cx, "home");
    assert_eq!(listed(cx), px(0.));
    assert_eq!(scrolled(&view, cx), page, "the page under it moved");
}
