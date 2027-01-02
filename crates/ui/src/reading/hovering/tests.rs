use std::sync::Arc;

use gpui::{
    AppContext as _, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point,
};
use model::{
    Document, DocumentSide,
    fixtures::{FakeGit, FakeLanguageServers, TARKKA_ROOT, reading, trusting},
};

use super::*;
use crate::{
    reading::tests::{settle, wheel},
    sign_in::SignIn,
    test_support::{init, px, run_frames},
};

/// A pull request at the file a language server finds problems in, and that file's document.
pub(in crate::reading) fn page(
    cx: &mut TestAppContext,
) -> (
    Entity<ReadingView>,
    Entity<Document>,
    &mut VisualTestContext,
) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let git = Arc::new(FakeGit::default());
        let (pull, _, forge) = reading::unfinished_on_forge(&git, cx);
        let projects = cx.new(|cx| {
            let mut projects = trusting(git);
            projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
            projects
        });
        let sign_in = cx.new(|_| SignIn::unanswered());
        ReadingView::pull_request(pull, forge, TARKKA_ROOT.into(), projects, sign_in, cx)
    });
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    settle(cx);
    let document = view.update_in(cx, |view, window, cx| {
        let file = view.unfinished().unwrap();
        view.go_to_file(file, window, cx);
        view.files[file].file.document.clone().unwrap()
    });
    settle(cx);
    (view, document, cx)
}

/// The middle of the character where `code` starts in `document`, in the window.
pub(in crate::reading) fn place(
    view: &Entity<ReadingView>,
    document: &Entity<Document>,
    code: &str,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    view.read_with(cx, |view, cx| {
        let text = document.read(cx).text();
        let offset = text.to_string().find(code).unwrap();
        let line = model::DiffLine::New(text.byte_to_line(offset));
        let row = view.lines.row_of(view.unfinished().unwrap(), line).unwrap();
        let at = view.painted.position_of(row, offset).unwrap();
        at + point(px(2.), px(6.))
    })
}

fn rest(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    run_frames(cx, HOVER_DELAY * 2);
}

#[gpui::test]
fn a_pull_requests_code_has_its_servers_colors(cx: &mut TestAppContext) {
    let (view, document, cx) = page(cx);
    view.read_with(cx, |view, cx| {
        let document = document.read(cx);
        assert_eq!(document.diagnostics().len(), 2);
        let call = document.text().to_string().find("waiting(&hold").unwrap();
        let spans = document.syntax_spans(&view.viewport, DocumentSide::New);
        let colored = spans
            .iter()
            .find(|span| span.bytes().start == call)
            .unwrap();
        assert_eq!(colored.role(), model::TokenRole::FunctionCall);
    });
}

#[gpui::test]
fn a_hint_shows_in_a_line_unless_it_would_take_another_row(cx: &mut TestAppContext) {
    let (view, document, cx) = page(cx);
    let line = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let text = document.read(cx).text();
            let offset = text.to_string().find("let said").unwrap();
            let line = model::DiffLine::New(text.byte_to_line(offset));
            let row = view.lines.row_of(view.unfinished().unwrap(), line).unwrap();
            (
                view.painted.text_of(row).unwrap(),
                view.geometry.top(row + 1) - view.geometry.top(row),
            )
        })
    };
    let (shown, height) = line(cx);
    assert!(shown.contains("waiting(boat: &hold"), "{shown}");
    // The line fits at some width its hint doesn't.
    let hidden = (200..1200).rev().step_by(4).find(|width| {
        cx.simulate_resize(gpui::size(px(*width as f32), px(900.)));
        settle(cx);
        let (shown, now) = line(cx);
        now == height && !shown.contains("boat: &")
    });
    assert!(hidden.is_some(), "it took another row");
}

#[gpui::test]
fn resting_on_code_shows_what_its_server_says(cx: &mut TestAppContext) {
    let (view, document, cx) = page(cx);
    let shows = |cx: &mut VisualTestContext| cx.debug_bounds("hover-card").is_some();
    let says = |view: &ReadingView| {
        let info = view.hover.as_ref().unwrap().info.as_ref().unwrap();
        info.document.code[0].text.clone()
    };
    let call = place(&view, &document, "waiting(&hold", cx);

    cx.simulate_mouse_move(call, None, Modifiers::none());
    cx.run_until_parked();
    assert!(!shows(cx), "it hasn't rested");
    run_frames(cx, HOVER_DELAY * 2);
    assert!(shows(cx));
    let said = view.read_with(cx, |view, _| says(view));
    assert!(said.contains("fn waiting(boat: &str) -> String"), "{said}");

    // It stays for the pointer to reach, and goes once that leaves.
    let card = cx.debug_bounds("hover-card").unwrap().center();
    rest(card, cx);
    assert!(shows(cx));
    let beside = point(px(1190.), call.y);
    rest(beside, cx);
    assert!(!shows(cx));

    // A name with a problem and nothing else to say.
    let misspelled = place(&view, &document, "nme", cx);
    rest(misspelled, cx);
    assert!(shows(cx));
    assert!(view.read_with(cx, |view, _| view.hover.as_ref().unwrap().info.is_none()));

    wheel(cx, misspelled);
    assert!(!shows(cx), "the code under it moved");
}
