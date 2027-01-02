//! The list Ctrl Tab opens, over the project's window.

use gpui::{AnyView, App, Context, Window};
use mock::Mock;
use model::{
    FileKey, RunKind, Source,
    fixtures::{self, TARKKA},
};

use super::{NextView, ProjectView};
use crate::{
    mock_window,
    project::{
        mocks::framed_on,
        tab_options::{TABS, TabsMode},
    },
    terminal,
};

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("view_switcher", "each_kind", |window, cx| {
            mock_window::set_terminals(cx);
            switching(show_each_kind, window, cx)
        }),
        // The files that made room for the one shown are still there to go back to.
        mock_window::mock("view_switcher", "tabs_off", |window, cx| {
            TABS.set(TabsMode::Off, cx);
            switching(|view, _, cx| show_files(view, 4, cx), window, cx)
        }),
        mock_window::mock("view_switcher", "many", |window, cx| {
            switching(show_many, window, cx)
        }),
    ]
}

/// Opens the list after `setup`.
fn switching(
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let open = move |view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>| {
        setup(view, window, cx);
        view.next_view(&NextView, window, cx);
    };
    framed_on(fixtures::projects(cx), TARKKA, open, window, cx)
}

/// Notes each one as it shows, since the view only hears of the last once they all have.
fn show_files(view: &mut ProjectView, count: usize, cx: &mut Context<ProjectView>) {
    let changes = view.worktree.changes(cx);
    for index in 0..changes.uncommitted.len().min(count) {
        (view.main_view).update(cx, |main_view, cx| main_view.select_uncommitted(index, cx));
        view.note_shown(cx);
    }
}

fn show_each_kind(view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>) {
    terminal::mocks::sample_run("cargo run", cx);
    let newest = view.worktree.changes(cx).commits[0].sha.clone();
    (view.main_view).update(cx, |main_view, cx| main_view.open_terminal(window, cx));
    view.note_shown(cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.show_run_log(RunKind::Project, "tarkka", cx)
    });
    view.note_shown(cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.open_page(&Source::Uncommitted, cx);
    });
    view.note_shown(cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.open_page(&Source::Commit(newest), cx);
    });
    view.note_shown(cx);
    for path in [
        fixtures::SYNTAX_SAMPLE,
        "README.md",
        "crates/ui/src/root.rs",
    ] {
        (view.main_view).update(cx, |main_view, cx| {
            main_view.select_uncommitted_path(path.as_ref(), cx)
        });
        view.note_shown(cx);
    }
}

/// More than the list has room for.
fn show_many(view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>) {
    for commit in view.worktree.changes(cx).commits.iter() {
        for file in fixtures::commit_files(&commit.sha) {
            let source = Source::Commit(commit.sha.clone());
            let path = file.path;
            (view.main_view).update(cx, |main_view, cx| {
                main_view.select(FileKey { source, path }, cx)
            });
            view.note_shown(cx);
        }
    }
    show_files(view, 3, cx);
}
