//! The project's window: tarkka's in each state, built from the sample changes, then harbor's
//! partway through a merge. What only changes the Changes panel is in that panel's own mocks.

mod reading_tab;

use std::path::Path;

use gpui::{AnyView, App, Context, Entity, Window};
use mock::Mock;
use model::{
    FileKey, Notice, Notices, ProjectId, Projects, Restore, RunKind, Source,
    fixtures::{self, DELETED_ON_OURS, DELETED_ON_THEIRS, FailingRead, HARBOR, TARKKA},
    stash_conflicted,
};
use theme::DensityPreset;

use super::{
    Control, FileLayout, Panel, ProjectView, StashVerb,
    files_options::{FileIcons, ICONS},
    main_view::{MainView, split::Side},
    tab_options::{PATH_ROW, TABS, TabsMode},
};
use crate::{
    editor::{CONFLICT_LAYOUT, ConflictLayout, Mode, SAVE, SaveMode},
    mock_window,
    pull_requests::{self, Finder},
};

impl ProjectView {
    /// Shows the pull requests `finder` has, and returns their page.
    pub(crate) fn set_pull_requests(
        &mut self,
        finder: Entity<Finder>,
        cx: &mut Context<Self>,
    ) -> Entity<pull_requests::Page> {
        let projects = self.worktree.projects.clone();
        let (panel, page) = pull_requests::views(finder, projects, cx);
        (self.rail).update(cx, |rail, _| rail.set_pull_requests(panel.into()));
        self.pull_requests = Some(page.clone().into());
        self.show_panel(Panel::PullRequests, cx);
        page
    }

    /// Shows that `control` isn't wired up yet, as if it had just been used.
    pub fn show_not_wired(&mut self, control: Control, cx: &mut Context<Self>) {
        self.show_lasting(control, Notice::not_wired(control.name()), cx);
    }

    /// Shows `notice` on `control`, as if it had just been used.
    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.show_lasting(control, notice, cx));
    }

    /// Picks how the shown panel shows files, as the mode switcher does.
    pub(crate) fn set_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.keep_editor_mode(mode, cx);
        let changes_shown = self.panel(cx) == Panel::Changes;
        (self.main_view).update(cx, |main_view, cx| {
            main_view.follow_panel(changes_shown, mode, cx)
        });
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    let mut mocks = window_mocks();
    mocks.extend(super::changes_panel::mocks());
    mocks.extend(super::conflict_screen::mocks());
    mocks.extend(reading_tab::mocks());
    mocks
}

fn window_mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("project", "opened", |window, cx| {
            mock_window::opened_on(fixtures::projects(cx), Some(TARKKA), window, cx).into()
        }),
        mock_window::mock("project", "pull_requests_not_wired", |window, cx| {
            framed(
                |view, _, cx| view.show_not_wired(Control::Panel(Panel::PullRequests), cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "stashed", |window, cx| {
            let projects = fixtures::stashed_projects(|files| files.clear(), cx);
            framed_on(projects, TARKKA, untouched, window, cx)
        }),
        mock_window::mock("project", "stash_popped_with_conflicts", |window, cx| {
            framed_on(
                fixtures::stash_popped_projects(cx),
                TARKKA,
                |view, _, cx| {
                    let control = Control::Stashed(StashVerb::Pop);
                    view.show_lasting(control, stash_conflicted(Restore::Pop), cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "discarded", |window, cx| {
            let projects = fixtures::discarded_projects(|file| file.name() == "palette.rs", cx);
            framed_on(projects, TARKKA, untouched, window, cx)
        }),
        mock_window::mock("project", "symbol_layout", |window, cx| {
            framed(
                |view, _, cx| {
                    let panel = view.changes_panel.clone();
                    panel.update(cx, |panel, cx| panel.set_layout(FileLayout::Symbols, cx));
                    open_tabs(view, 1, 0, cx);
                    // Once the view hears of the layout, which takes back any symbol picked.
                    let main_view = view.main_view.clone();
                    cx.defer(move |cx| {
                        main_view.update(cx, |main_view, cx| main_view.select_symbol(1, cx))
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "no_changes", |window, cx| {
            reading(fixtures::clean_projects(), window, cx)
        }),
        mock_window::mock("project", "loading", |window, cx| {
            reading(fixtures::loading_projects(cx), window, cx)
        }),
        mock_window::mock("project", "read_failed", |window, cx| {
            reading(fixtures::failing_projects(FailingRead::Changes), window, cx)
        }),
        mock_window::mock("project", "file_failed", |window, cx| {
            reading(
                fixtures::failing_projects(FailingRead::Versions),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "binary_file", |window, cx| {
            framed_on(
                fixtures::image_projects(cx),
                TARKKA,
                in_main_view(|main_view, _, cx| main_view.select_uncommitted(0, cx)),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "changes_folded", |window, cx| {
            framed_main(
                |main_view, _, cx| main_view.select_uncommitted(5, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "file_mode", |window, cx| {
            framed(
                |view, _, cx| {
                    (view.main_view)
                        .update(cx, |main_view, cx| main_view.select_uncommitted(5, cx));
                    view.set_editor_mode(Mode::File, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "unsaved", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            framed_main(
                |main_view, window, cx| {
                    main_view.select_uncommitted(0, cx);
                    main_view.type_when_open("// TODO: ", window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs_overflowing", |window, cx| {
            framed(|view, _, cx| open_tabs(view, usize::MAX, 0, cx), window, cx)
        }),
        mock_window::mock("project", "tab_menu", |window, cx| {
            framed(
                |view, window, cx| {
                    open_tabs(view, 4, 1, cx);
                    let at = at(window, 440., 56.);
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.show_tab_menu(1, at, Some(1), window, cx)
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "close_unsaved_several", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            framed(
                |view, window, cx| {
                    open_tabs(view, 4, 0, cx);
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.ask_to_close(&[1, 2], &[1, 2, 3], window, cx)
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs_preview", |window, cx| {
            TABS.set(TabsMode::Preview, cx);
            framed_main(
                |main_view, _, cx| {
                    for index in 0..2 {
                        main_view.select_uncommitted(index, cx);
                        main_view.keep_tab(index, cx);
                    }
                    main_view.select_uncommitted(2, cx);
                    main_view.select_uncommitted(3, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs_without_path_row", |window, cx| {
            PATH_ROW.set(false, cx);
            framed(|view, _, cx| open_tabs(view, 4, 1, cx), window, cx)
        }),
        mock_window::mock("project", "tabs_off", |window, cx| {
            TABS.set(TabsMode::Off, cx);
            framed(|view, _, cx| open_tabs(view, 4, 1, cx), window, cx)
        }),
        mock_window::mock("project", "split_right", |window, cx| {
            framed(
                |view, window, cx| split_log(view, false, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "split_down", |window, cx| {
            framed(
                |view, window, cx| split_log(view, true, window, cx),
                window,
                cx,
            )
        }),
        // A tab dragged to the right edge of the main view lights the half dropping it would make.
        mock_window::mock("project", "split_zone", |window, cx| {
            framed(
                |view, _, cx| {
                    open_tabs(view, 3, 1, cx);
                    (view.main_view)
                        .update(cx, |main_view, _| main_view.show_split_zone(Side::Right));
                },
                window,
                cx,
            )
        }),
        // A pull that rebases stopped on a conflict. Abort stands where Pull was, and the commit
        // box continues the rebase with the commit's own message.
        mock_window::mock("project", "rebase_stopped", |window, cx| {
            framed_on(
                fixtures::rebasing_projects(cx),
                HARBOR,
                untouched,
                window,
                cx,
            )
        }),
        mock_window::mock("project", "merge_stopped", |window, cx| {
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                |view, _, cx| {
                    (view.changes_panel).update(cx, |panel, cx| panel.merge_stopped(cx));
                },
                window,
                cx,
            )
        }),
        // The last conflict in the file settled, so it can be marked resolved.
        mock_window::mock("project", "no_conflicts_left", |window, cx| {
            let setup = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<MainView>| {
                main_view.select_uncommitted(0, cx);
                main_view.settle_when_open(false, cx);
            };
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                in_main_view(setup),
                window,
                cx,
            )
        }),
        // Every conflict settled, but a marker of one was left behind, so Mark resolved asks.
        mock_window::mock("project", "marker_left", |window, cx| {
            let setup = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<MainView>| {
                main_view.select_uncommitted(0, cx);
                main_view.leave_marker_when_open(cx);
            };
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                in_main_view(setup),
                window,
                cx,
            )
        }),
        // Marked resolved, which staged it. The same spot leads to the next conflicted file.
        mock_window::mock("project", "marked_resolved", |window, cx| {
            let setup = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<MainView>| {
                main_view.select_uncommitted(0, cx);
                main_view.settle_when_open(true, cx);
            };
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                in_main_view(setup),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "deleted_on_theirs", |window, cx| {
            deleted_side(DELETED_ON_THEIRS, window, cx)
        }),
        mock_window::mock("project", "deleted_on_theirs_inline", |window, cx| {
            CONFLICT_LAYOUT.set(ConflictLayout::Inline, cx);
            deleted_side(DELETED_ON_THEIRS, window, cx)
        }),
        mock_window::mock("project", "deleted_on_ours", |window, cx| {
            deleted_side(DELETED_ON_OURS, window, cx)
        }),
        mock_window::fixed("project", "some_staged_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(untouched, window, cx)
        }),
        mock_window::mock("files_panel", "calm", |window, cx| {
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::mock("files_panel", "filtered", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_panel(Panel::Files, cx);
                    (view.files_panel).update(cx, |panel, cx| panel.set_file_filter("palette", cx));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "collapsed", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_panel(Panel::Files, cx);
                    // Once the panel hears of the open file, which unfolds the folders to it.
                    let panel = view.files_panel.clone();
                    cx.defer(move |cx| panel.update(cx, |panel, cx| panel.fold_all(cx)));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "mono", |window, cx| {
            ICONS.set(FileIcons::Mono, cx);
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::fixed("files_panel", "dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::mock("files_panel", "new_file", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", false, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_taken", |window, cx| {
            framed(
                |view, window, cx| {
                    let open = view.main_view.read(cx).shown_uncommitted(cx);
                    let open = open.as_deref().and_then(Path::file_name);
                    let name = open.map(|name| name.to_string_lossy().into_owned());
                    new_file_named(view, &name.unwrap_or_default(), true, window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_refused", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "../outside.rs", true, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_created", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", true, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "menu_on_folder", |window, cx| {
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 190., 182.);
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu("crates", true, at, Some(0), window, cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "menu_on_file", |window, cx| {
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 240., 362.);
                    let path = "crates/components/src/palette.rs";
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu(path, false, at, None, window, cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_from_menu", |window, cx| {
            framed(
                |view, window, cx| view.new_file_in("crates/theme/src".into(), window, cx),
                window,
                cx,
            )
        }),
        mock_window::fixed("files_panel", "new_file_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", false, window, cx),
                window,
                cx,
            )
        }),
    ]
}

/// Starts naming a new file `name` in the open file's folder, as Ctrl N and typing do, and
/// presses Enter once it's typed if `create`.
fn new_file_named(
    view: &mut ProjectView,
    name: &str,
    create: bool,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    view.new_file(window, cx);
    (view.files_panel).update(cx, |panel, cx| match create {
        true => panel.create_new_file(name, window, cx),
        false => panel.name_new_file(name, cx),
    });
}

/// Harbor's window with the merge stopped on files one side deleted, showing the one at `path`.
fn deleted_side(path: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    framed_on(
        fixtures::deleted_side_projects(cx),
        HARBOR,
        |view, _, cx| {
            (view.main_view).update(cx, |main_view, cx| {
                main_view.select_uncommitted_path(path.as_ref(), cx)
            })
        },
        window,
        cx,
    )
}

/// The tarkka project's window on `projects`, which it reads its changes from as the app does.
fn reading(projects: Projects, window: &mut Window, cx: &mut App) -> AnyView {
    // A failed read posts a toast, whose timer drains on the notices' clock.
    Notices::global(cx).update(cx, |notices, _| notices.as_of = Some(fixtures::as_of()));
    mock_window::tarkka_on(projects, Some(TARKKA), window, cx).into()
}

/// The point `x`, `y` in the window, in dp.
pub(super) fn at(window: &Window, x: f32, y: f32) -> gpui::Point<gpui::Pixels> {
    let rem = window.rem_size();
    gpui::point(theme::dp(x).to_pixels(rem), theme::dp(y).to_pixels(rem))
}

fn untouched(_: &mut ProjectView, _: &mut Window, _: &mut Context<ProjectView>) {}

/// Opens up to `count` uncommitted files each in a tab, and with `usize::MAX` every commit's files
/// too, then selects the `selected`th uncommitted one.
fn open_tabs(view: &mut ProjectView, count: usize, selected: usize, cx: &mut Context<ProjectView>) {
    let changes = view.worktree.changes(cx);
    (view.main_view).update(cx, |main_view, cx| {
        for index in 0..changes.uncommitted.len().min(count) {
            main_view.select_uncommitted(index, cx);
        }
        if count == usize::MAX {
            for commit in changes.commits.iter() {
                for file in commit.files.iter() {
                    let source = Source::Commit(commit.sha.clone());
                    let path = file.path.clone();
                    main_view.select(FileKey { source, path }, None, cx);
                }
            }
        }
        main_view.select_uncommitted(selected, cx);
    });
}

/// Opens three uncommitted files and the log of `cargo run`, then moves the log into a half of its own, right
/// of the files or below them.
fn split_log(
    view: &mut ProjectView,
    down: bool,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    open_tabs(view, 3, 1, cx);
    crate::terminal::mocks::sample_run("cargo run", cx);
    let side = if down { Side::Bottom } else { Side::Right };
    (view.main_view).update(cx, |main_view, cx| {
        main_view.show_run_log(RunKind::Project, "tarkka", cx);
        main_view.split_tab(3, side, window, cx);
    });
}

/// The tarkka project's window on the sample changes, with its view set up by `setup`.
fn framed(
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(fixtures::projects(cx), TARKKA, setup, window, cx)
}

/// [`framed`] with its main view set up by `setup`.
fn framed_main(
    setup: fn(&mut MainView, &mut Window, &mut Context<MainView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(
        fixtures::projects(cx),
        TARKKA,
        in_main_view(setup),
        window,
        cx,
    )
}

/// `setup` for the main view, as a setup for the view it's in.
fn in_main_view(
    setup: fn(&mut MainView, &mut Window, &mut Context<MainView>),
) -> impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>) {
    move |view, window, cx| {
        (view.main_view).update(cx, |main_view, cx| setup(main_view, window, cx))
    }
}

/// [`framed`] on `projects`, a variation on the samples, showing `project`.
pub(super) fn framed_on(
    projects: Projects,
    project: ProjectId,
    setup: impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tarkka = mock_window::tarkka_on(projects, Some(project), window, cx);
    let view = tarkka
        .read(cx)
        .project_view()
        .expect("the window opens on a project");
    view.update(cx, |view, cx| setup(view, window, cx));
    tarkka.into()
}
