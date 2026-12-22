//! The reading view's mocks, on invented pull requests: one of everyday size and one that
//! changes 657 files.

use gpui::{AnyView, App, AppContext, Context, Focusable, Window};
use mock::Mock;
use model::fixtures::reading::{self, ChangedFile};
use theme::DensityPreset;

use super::{FindFile, ReadFile, ReadingView, ShowKeys, StepBack, StepForward};
use crate::mock_window;

fn files(files: Vec<ChangedFile>) -> Vec<ReadFile> {
    files
        .into_iter()
        .map(|file| ReadFile {
            change: file.change,
            document: Some(file.document),
        })
        .collect()
}

/// What happens once the page is laid out.
type Then = fn(&mut ReadingView, &mut Window, &mut Context<ReadingView>);

fn open(
    title: &'static str,
    read: Vec<ReadFile>,
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    crate::declare_settings(cx);
    let view = cx.new(|cx| ReadingView::new(title, read, cx));
    window.focus(&view.focus_handle(cx), cx);
    view.update(cx, |view, _| view.then = Some(then));
    view.into()
}

fn everyday(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let read = reading::everyday(cx);
    let title = "#418 Hold boats for late trains";
    open(title, files(read), then, window, cx)
}

fn sweeping(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let read = reading::sweeping(cx);
    let title = "#431 Give every pier its own type";
    open(title, files(read), then, window, cx)
}

fn step(view: &mut ReadingView, times: usize, window: &mut Window, cx: &mut Context<ReadingView>) {
    for _ in 0..times {
        view.step_forward(&StepForward, window, cx);
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("reading", "everyday", |window, cx| {
            everyday(|_, _, _| {}, window, cx)
        }),
        // Partway, with files read and the highlight on the one that's deleted.
        mock_window::mock("reading", "partway", |window, cx| {
            everyday(|view, window, cx| step(view, 17, window, cx), window, cx)
        }),
        mock_window::mock("reading", "sweeping", |window, cx| {
            sweeping(
                |view, window, cx| {
                    view.go_to_file(214, window, cx);
                    step(view, 2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "keys", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 3, window, cx);
                    view.step_back(&StepBack, window, cx);
                    view.show_keys(&ShowKeys, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "find", |window, cx| {
            sweeping(
                |view, window, cx| {
                    view.find_file(&FindFile, window, cx);
                    let find = view.find.clone();
                    find.update(cx, |find, cx| find.set_text("tide state", cx));
                    view.pick(1, cx);
                },
                window,
                cx,
            )
        }),
        // Every line of the first file's folds shown, where the editor would open them.
        mock_window::fixed("reading", "folds_open", |window, cx| {
            everyday(
                |view, window, cx| {
                    let file = view.current_file();
                    view.reveal(file + 2, 0..400, cx);
                    view.go_to_file(file + 2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            everyday(|view, window, cx| step(view, 16, window, cx), window, cx)
        }),
        mock_window::fixed("reading", "empty", |window, cx| {
            open("#420 Tidy up", Vec::new(), |_, _, _| {}, window, cx)
        }),
    ]
}
