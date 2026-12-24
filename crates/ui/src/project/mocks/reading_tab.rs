//! The page of everything uncommitted, or of a commit, in a tab of the project's window, beside the
//! Changes panel that lists its files: on files in each state, and while they're read or can't be.

use std::time::Duration;

use gpui::{AnyView, App, Context, Task, Window};
use mock::Mock;
use model::{
    FileChange, Load, Opened, Opening, Source,
    fixtures::{self, TARKKA},
};

use super::framed_on;
use crate::{mock_window, project::ProjectView, reading::ReadingView};

/// Long enough to see the whole wait.
const SLOW_READ: Duration = Duration::from_millis(1500);

pub(super) fn mocks() -> Vec<Mock> {
    vec![
        // On one that's partly staged.
        mock_window::mock("reading_tab", "partly_staged", |window, cx| {
            uncommitted(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading_tab", "keys", |window, cx| {
            uncommitted(
                |view, window, cx| on_page(view, ReadingView::open_keys, window, cx),
                window,
                cx,
            )
        }),
        // A comment, and another that was deleted.
        mock_window::mock("reading_tab", "dropped", |window, cx| {
            uncommitted(
                |view, window, cx| on_page(view, ReadingView::show_dropped, window, cx),
                window,
                cx,
            )
        }),
        // With a comment, which can't be sent from here.
        mock_window::fixed("reading_tab", "commented", |window, cx| {
            uncommitted(
                |view, window, cx| on_page(view, ReadingView::show_comment, window, cx),
                window,
                cx,
            )
        })
        .size(960., 640.),
        // On a staged file.
        mock_window::mock("reading_tab", "staged", |window, cx| {
            uncommitted(|view, _, cx| show(view, "row.rs", cx), window, cx)
        }),
        // On a deleted file, which can be staged but not edited.
        mock_window::mock("reading_tab", "partway", |window, cx| {
            uncommitted(|view, _, cx| show(view, "fuzzy.rs", cx), window, cx)
        }),
        mock_window::mock("reading_tab", "commit", |window, cx| {
            framed_on(
                fixtures::projects(cx),
                TARKKA,
                |view, _, cx| {
                    let newest = view.worktree.changes(cx).commits[0].sha.clone();
                    (view.changes_panel)
                        .update(cx, |panel, cx| panel.toggle_commit(newest.clone(), cx));
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.open_page(&Source::Commit(newest), cx);
                    });
                },
                window,
                cx,
            )
        }),
        // Blank for a moment, then a spinner, then the files. A picture has only the blank page.
        mock_window::mock("reading_tab", "opening", |window, cx| {
            uncommitted(|view, _, cx| read(view, slowly, cx), window, cx)
        }),
        mock_window::mock("reading_tab", "loading", |window, cx| {
            uncommitted(
                |view, _, cx| {
                    read(view, slowly, cx);
                    (view.main_view).update(cx, |main_view, cx| main_view.show_page_spinner(cx));
                },
                window,
                cx,
            )
        }),
        // One that couldn't be read, between a binary file and ones that could.
        mock_window::mock("reading_tab", "file_failed", |window, cx| {
            framed_on(fixtures::image_projects(cx), TARKKA, on_failed, window, cx)
        }),
        mock_window::fixed("reading_tab", "narrow", |window, cx| {
            uncommitted(|_, _, _| {}, window, cx)
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_file_failed", |window, cx| {
            uncommitted(on_failed, window, cx)
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_trying_again", |window, cx| {
            uncommitted(
                |view, window, cx| {
                    on_failed(view, window, cx);
                    on_page(view, ReadingView::show_trying_again, window, cx);
                },
                window,
                cx,
            )
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_long_name", |window, cx| {
            uncommitted(on_long_name, window, cx)
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_writing", |window, cx| {
            uncommitted(
                |view, window, cx| on_page(view, ReadingView::show_writing, window, cx),
                window,
                cx,
            )
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_comments", |window, cx| {
            uncommitted(
                |view, window, cx| on_page(view, ReadingView::show_own_comment, window, cx),
                window,
                cx,
            )
        })
        .size(720., 690.),
    ]
}

fn uncommitted(
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(fixtures::projects(cx), TARKKA, setup, window, cx)
}

fn on_page(
    view: &mut ProjectView,
    then: fn(&mut ReadingView, &mut Window, &mut Context<ReadingView>),
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    (view.main_view).update(cx, |main_view, cx| main_view.on_page(then, window, cx));
}

/// Goes to the uncommitted file named `name`, as clicking it in the Changes panel does.
fn show(view: &mut ProjectView, name: &str, cx: &mut Context<ProjectView>) {
    let changes = view.worktree.changes(cx);
    let mut files = changes.uncommitted.iter();
    let file = files.find(|file| file.name() == name);
    let key = model::FileKey {
        source: Source::Uncommitted,
        path: file.expect("the sample changes it").path.clone(),
    };
    (view.main_view).update(cx, |main_view, cx| main_view.show_change(key, None, cx));
}

/// Has the page show the uncommitted files as `reading` them goes, until it reads them again.
fn read(
    view: &mut ProjectView,
    reading: fn(&FileChange, Opening, &mut App) -> Task<Load<Opened>>,
    cx: &mut Context<ProjectView>,
) {
    let files = view.worktree.changes(cx).uncommitted.clone();
    read_files(view, files, reading, cx);
}

/// Has the page show `files` in place of the uncommitted ones they're read from, in order.
fn read_files(
    view: &mut ProjectView,
    files: Vec<FileChange>,
    reading: fn(&FileChange, Opening, &mut App) -> Task<Load<Opened>>,
    cx: &mut Context<ProjectView>,
) {
    let changes = view.worktree.changes(cx);
    let paths = changes.uncommitted.iter().map(|file| file.path.clone());
    let openings = view.worktree.projects.update(cx, |projects, cx| {
        projects.open_files(&view.worktree.path, &Source::Uncommitted, paths, cx)
    });
    let read = (files.into_iter().zip(openings))
        .map(|(file, opening)| {
            let opening = reading(&file, opening, cx);
            (file, opening)
        })
        .collect();
    (view.main_view).update(cx, |main_view, cx| main_view.read_on_page(read, cx));
}

fn slowly(_: &FileChange, opening: Opening, cx: &mut App) -> Task<Load<Opened>> {
    let wait = cx.background_executor().timer(SLOW_READ);
    cx.foreground_executor().spawn(async move {
        wait.await;
        opening.await
    })
}

/// Gives the first file a name too long for its title.
fn on_long_name(view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>) {
    let mut files = view.worktree.changes(cx).uncommitted.clone();
    files[0].path = "crates/components/src/command_palette_keyboard_navigation_and_selection_integration_tests.rs".into();
    let reading =
        |_: &FileChange, opening: Opening, cx: &mut App| cx.foreground_executor().spawn(opening);
    read_files(view, files, reading, cx);
}

/// Shows row.rs, which couldn't be read.
fn on_failed(view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>) {
    let reading = |file: &FileChange, opening: Opening, cx: &mut App| match &*file.name() {
        "row.rs" => Task::ready(Load::Failed("fatal: unable to read 8c1f04e".into())),
        _ => cx.foreground_executor().spawn(opening),
    };
    read(view, reading, cx);
    show(view, "row.rs", cx);
}
