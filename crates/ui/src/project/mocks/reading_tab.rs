//! Everything a commit or the uncommitted work changes, on one page in a tab of the project's
//! window. The Changes panel beside it lists the files and follows the one being read. The page
//! is opened here, since nothing in the app opens it yet.

use std::{path::Path, sync::Arc, time::Duration};

use gpui::{AnyView, App, AppContext, Context, Entity, Task, Window};
use mock::Mock;
use model::{
    FileChange, FileKey, FileStatus, Load, Opened, Projects, Source,
    fixtures::{self, TARKKA},
};
use theme::DensityPreset;

use super::framed_on;
use crate::{
    mock_window,
    project::ProjectView,
    reading::{ReadFile, ReadingEvent, ReadingView, Subject},
};

const COMMIT: &str = "5e35ea9";
/// Long enough to see the whole wait.
const SLOW_READ: Duration = Duration::from_millis(1500);

/// How reading the files goes.
#[derive(Clone, Copy)]
enum Reading {
    /// They're there at once.
    Quick,
    /// They come after `SLOW_READ`.
    Slow,
    /// The files with these names can't be read.
    Without(&'static [&'static str]),
    Failing(&'static str),
}

/// What happens to the page once its files are laid out.
type Then = fn(&mut ReadingView, &mut Window, &mut Context<ReadingView>);

pub(super) fn mocks() -> Vec<Mock> {
    vec![
        // One file partly staged, two staged and the rest not.
        mock_window::mock("reading_tab", "uncommitted", |window, cx| {
            uncommitted(Reading::Quick, |_, _, _| {}, window, cx)
        }),
        // On a staged file.
        mock_window::mock("reading_tab", "staged", |window, cx| {
            uncommitted(
                Reading::Quick,
                |view, window, cx| view.show_file("row.rs", window, cx),
                window,
                cx,
            )
        }),
        // On a deleted file, which can be staged but not edited.
        mock_window::mock("reading_tab", "partway", |window, cx| {
            uncommitted(
                Reading::Quick,
                |view, window, cx| view.show_file("fuzzy.rs", window, cx),
                window,
                cx,
            )
        }),
        mock_window::fixed("reading_tab", "dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            uncommitted(Reading::Quick, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading_tab", "commit", |window, cx| {
            framed_on(
                fixtures::projects(cx),
                TARKKA,
                |view, window, cx| {
                    (view.changes_panel)
                        .update(cx, |panel, cx| panel.toggle_commit(COMMIT.into(), cx));
                    // Once the first of its files has opened, as it does today.
                    cx.defer_in(window, |view, window, cx| {
                        let source = Source::Commit(COMMIT.into());
                        (view.main_view).update(cx, |main_view, cx| {
                            main_view.close_commit_files(&source, cx)
                        });
                        open(view, source, Reading::Quick, |_, _, _| {}, window, cx);
                    });
                },
                window,
                cx,
            )
        }),
        // Blank for a moment, then a spinner, then the files. A picture has only the blank page.
        mock_window::mock("reading_tab", "opening", |window, cx| {
            uncommitted(Reading::Slow, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading_tab", "loading", |window, cx| {
            framed_on(
                fixtures::projects(cx),
                TARKKA,
                |view, window, cx| {
                    let source = Source::Uncommitted;
                    let page = open(view, source, Reading::Slow, |_, _, _| {}, window, cx);
                    page.update(cx, |page, cx| page.show_spinner(cx));
                },
                window,
                cx,
            )
        }),
        // One that couldn't be read, between a binary file and ones that could.
        mock_window::mock("reading_tab", "file_failed", |window, cx| {
            let projects = with_binary(cx);
            uncommitted_on(
                projects,
                Reading::Without(&["row.rs"]),
                |view, window, cx| view.show_file("row.rs", window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("reading_tab", "conflicts", |window, cx| {
            let projects = fixtures::stash_popped_projects(cx);
            uncommitted_on(projects, Reading::Quick, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading_tab", "failed", |window, cx| {
            let why = "`git cat-file --batch` failed in ~/Projects/tarkka: \
                fatal: not a git repository";
            uncommitted(Reading::Failing(why), |_, _, _| {}, window, cx)
        }),
        mock_window::fixed("reading_tab", "narrow", |window, cx| {
            uncommitted(Reading::Quick, |_, _, _| {}, window, cx)
        })
        .size(720., 690.),
        mock_window::fixed("reading_tab", "narrow_file_failed", |window, cx| {
            uncommitted(
                Reading::Without(&["row.rs"]),
                |view, window, cx| view.show_file("row.rs", window, cx),
                window,
                cx,
            )
        })
        .size(720., 690.),
    ]
}

/// The sample projects with an image among tarkka's uncommitted files.
fn with_binary(cx: &mut App) -> Projects {
    fixtures::changed_projects(
        |changes| {
            let image = FileChange {
                path: "assets/icon.png".into(),
                index: None,
                worktree: Some(FileStatus::Modified),
                added: 0,
                removed: 0,
                symbols: Vec::new(),
                ..changes.uncommitted[0].clone()
            };
            changes.uncommitted.insert(0, image);
        },
        cx,
    )
}

fn uncommitted(reading: Reading, then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    uncommitted_on(fixtures::projects(cx), reading, then, window, cx)
}

fn uncommitted_on(
    projects: Projects,
    reading: Reading,
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let setup = |view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>| {
        open(view, Source::Uncommitted, reading, then, window, cx);
    };
    framed_on(projects, TARKKA, setup, window, cx)
}

/// Opens what `source` changes in a tab. Staging, editing and trying again work from it.
fn open(
    view: &mut ProjectView,
    source: Source,
    reading: Reading,
    then: Then,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) -> Entity<ReadingView> {
    let subject = match &source {
        Source::Uncommitted => Subject::Uncommitted,
        Source::Commit(sha) => {
            let changes = view.worktree.changes(cx);
            let commit = changes.commits.iter().find(|commit| commit.sha == *sha);
            Subject::Commit {
                sha: sha.to_string(),
                title: commit.map_or_else(String::new, |commit| commit.title.to_string()),
            }
        }
    };
    let page = cx.new(|cx| {
        let mut page = ReadingView::still_reading(subject, cx).listed_beside();
        page.once_laid_out(then);
        page
    });
    (view.main_view).update(cx, |main_view, cx| main_view.open_tab(page.clone(), cx));
    window.focus(&gpui::Focusable::focus_handle(&page, cx), cx);

    let mut shown = None;
    let of = source.clone();
    cx.observe(&page, move |view, page, cx| {
        let path = page.read(cx).reading().map(Path::to_path_buf);
        if path != shown {
            shown = path.clone();
            let key = path.map(|path| FileKey {
                source: of.clone(),
                path,
            });
            (view.changes_panel).update(cx, |panel, cx| panel.set_selected(key, None, cx));
        }
    })
    .detach();
    let of = source.clone();
    cx.subscribe(&page, move |view, page, event, cx| match event {
        ReadingEvent::ToggleStaged(path) => {
            (view.changes_panel).update(cx, |panel, cx| panel.toggle_staged(path, cx))
        }
        ReadingEvent::Open(path) => {
            let key = FileKey {
                source: of.clone(),
                path: path.clone(),
            };
            (view.main_view).update(cx, |main_view, cx| main_view.select(key, None, cx))
        }
        ReadingEvent::ReadAgain(path) => {
            let opening = open_files(view, &of, Some(path), cx);
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                for (change, opened) in opening {
                    let file = read_file(change, opened.await, Reading::Quick);
                    page.update(cx, |page, cx| page.replace_file(file, cx)).ok();
                }
            })
            .detach();
        }
        ReadingEvent::ReadAllAgain => read(view, &page, of.clone(), Reading::Quick, cx),
    })
    .detach();
    if source == Source::Uncommitted {
        let page = page.downgrade();
        let state = view.worktree.state.clone();
        let mut shown = view.worktree.changes(cx);
        cx.observe(&state, move |view, _, cx| {
            let changes = view.worktree.changes(cx);
            if Arc::ptr_eq(&changes, &shown) {
                return;
            }
            shown = changes;
            let opening = open_files(view, &Source::Uncommitted, None, cx);
            let page = page.clone();
            cx.spawn(async move |_, cx| {
                let mut files = Vec::new();
                for (change, opened) in opening {
                    files.push(read_file(change, opened.await, Reading::Quick));
                }
                page.update(cx, |page, cx| page.set_files(files, cx)).ok();
            })
            .detach();
        })
        .detach();
    }
    read(view, &page, source, reading, cx);
    page
}

/// Reads the files of `source` and shows them on `page`.
fn read(
    view: &mut ProjectView,
    page: &Entity<ReadingView>,
    source: Source,
    reading: Reading,
    cx: &mut Context<ProjectView>,
) {
    if let Reading::Failing(why) = reading {
        return page.update(cx, |page, cx| page.failed(why, cx));
    }
    let opening = open_files(view, &source, None, cx);
    let wait = match reading {
        Reading::Slow => cx.background_executor().timer(SLOW_READ),
        _ => Task::ready(()),
    };
    let page = page.downgrade();
    cx.spawn(async move |_, cx| {
        let mut files = Vec::new();
        for (change, opening) in opening {
            files.push(read_file(change, opening.await, reading));
        }
        wait.await;
        page.update(cx, |page, cx| page.loaded(files, Vec::new(), cx))
            .ok();
    })
    .detach();
}

/// Starts opening the files of `source`, or `only` the one with this path.
fn open_files(
    view: &mut ProjectView,
    source: &Source,
    only: Option<&Path>,
    cx: &mut Context<ProjectView>,
) -> Vec<(FileChange, impl Future<Output = Load<Opened>> + use<>)> {
    let changes = view.worktree.changes(cx);
    let files = match source {
        Source::Uncommitted => changes.uncommitted.clone(),
        Source::Commit(sha) => {
            let commit = changes.commits.iter().find(|commit| commit.sha == *sha);
            commit.map_or_else(Vec::new, |commit| commit.files.to_vec())
        }
    };
    let worktree = view.worktree.path.clone();
    view.worktree.projects.update(cx, |projects, cx| {
        files
            .into_iter()
            .filter(|change| only.is_none_or(|path| path == change.path))
            .map(|change| {
                let key = FileKey {
                    source: source.clone(),
                    path: change.path.clone(),
                };
                (change, projects.open_document(worktree.clone(), key, cx))
            })
            .collect()
    })
}

fn read_file(change: FileChange, opened: Load<Opened>, reading: Reading) -> ReadFile {
    let fails = matches!(reading, Reading::Without(names) if names.contains(&&*change.name()));
    let image = change.path.extension().is_some_and(|kind| kind == "png");
    let (document, failed) = match opened {
        _ if fails => (None, Some("fatal: unable to read 8c1f04e".into())),
        _ if image => (None, None),
        Load::Ready(Opened::Document(document)) => (Some(document), None),
        Load::Failed(why) => (None, Some(why)),
        _ => (None, None),
    };
    ReadFile {
        change,
        document,
        failed,
    }
}
