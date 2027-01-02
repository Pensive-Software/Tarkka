//! The project's window: tarkka's in each state, built from the sample changes, then harbor's
//! partway through a merge. What only changes the Changes panel is in that panel's own mocks.

mod markdown;
mod open_pull_request;
mod reading_tab;

use std::{path::Path, sync::Arc};

use gpui::{AnyView, App, Context, Entity, Task, Window};
use mock::Mock;
use model::{
    FileKey, Notice, Notices, ProjectId, Projects, RunKind, Source,
    fixtures::{
        self, DOTFILES, FailingRead, FakeLanguageServers, HARBOR, TARKKA,
        pull_requests::branch_files,
    },
};
use theme::DensityPreset;

use super::{
    ChangesPanel, Control, Panel, ProjectView,
    files_options::{FileIcons, ICONS},
    files_panel::Clicked,
    main_view::{MainView, split::Side},
    tab_options::{PATH_ROW, TABS, TabsMode},
};
use crate::{
    blame::toggle_blame,
    editor::{Mode, SAVE, SaveMode},
    mock_window,
    pull_requests::{FiltersPanel, Finder, Page},
    reading::ReadingView,
    sign_in::{Ask, Step},
};

impl ProjectView {
    /// Shows what `finder` finds without reading its list, so it stays as it is.
    pub(crate) fn set_pull_requests(
        &mut self,
        finder: Entity<Finder>,
        cx: &mut Context<Self>,
    ) -> Entity<Page> {
        self.make_pull_requests(finder, cx);
        let shown = self.pull_requests.as_mut();
        if let Some(committed) = shown.and_then(|shown| shown.committed.as_mut()) {
            (committed.files, committed._reading) = (Some(branch_files()), Task::ready(()));
        }
        self.follow_branch(cx);
        (self.rail).update(cx, |rail, cx| rail.show(Panel::PullRequests, cx));
        let shown = self.pull_requests.as_ref();
        shown.expect("it was just made").page.clone()
    }

    /// The filters and the list.
    pub(crate) fn pull_request_list(&self) -> Option<(Entity<FiltersPanel>, Entity<Page>)> {
        let shown = self.pull_requests.as_ref()?;
        Some((shown.filters.clone(), shown.page.clone()))
    }

    /// The one that's open in place of the list.
    pub(crate) fn open_pull(&self) -> Option<Entity<ReadingView>> {
        let shown = self.pull_requests.as_ref()?;
        Some(shown.open.as_ref()?.view.clone())
    }

    /// Runs `step` in a terminal and types `typed` into it, then does what `ask` says. A list
    /// that's read again would change what shows, so going back only shows the page.
    pub(crate) fn run_and_ask(
        &mut self,
        step: Step,
        typed: &str,
        ask: Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow_sign_in(Ask::Run(step), window, cx);
        let shown = self.pull_requests.as_ref().expect("the page was made");
        let terminal = shown.sign_in.read(cx).terminal().cloned();
        let terminal = terminal.expect("the sample shell is available");
        terminal.update(cx, |terminal, cx| terminal.write(typed.as_bytes(), cx));
        match ask {
            Ask::GoBack => (self.rail).update(cx, |rail, cx| rail.show(Panel::PullRequests, cx)),
            ask => self.follow_sign_in(ask, window, cx),
        }
    }

    pub fn show_not_wired(&mut self, control: Control, cx: &mut Context<Self>) {
        self.show_lasting(control, Notice::not_wired(control.name()), cx);
    }

    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.show_lasting(control, notice, cx));
    }

    pub(crate) fn set_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        (self.main_view).update(cx, |main_view, cx| main_view.pick_mode(mode, cx));
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    let mut mocks = window_mocks();
    mocks.extend(super::changes_panel::mocks());
    mocks.extend(super::conflict_screen::mocks());
    mocks.extend(markdown::mocks());
    mocks.extend(open_pull_request::mocks());
    mocks.extend(reading_tab::mocks());
    mocks.extend(super::view_switcher::mocks());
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
            let projects = fixtures::stash_popped_projects(cx);
            framed_on(projects, TARKKA, untouched, window, cx)
        }),
        mock_window::mock("project", "cherry_pick_stopped", |window, cx| {
            let projects = fixtures::cherry_picking_projects(cx);
            framed_on(projects, DOTFILES, untouched, window, cx)
        }),
        mock_window::mock("project", "discarded", |window, cx| {
            let projects = fixtures::discarded_projects(|file| file.name() == "palette.rs", cx);
            framed_on(projects, TARKKA, untouched, window, cx)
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
        mock_window::mock("project", "git_missing", |window, cx| {
            mock_window::set_terminals(cx);
            reading(fixtures::failing_projects(FailingRead::NoGit), window, cx)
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
        // Opened from the Files panel, and still there beside the Changes panel.
        mock_window::mock("project", "unchanged_file", |window, cx| {
            framed_on(
                fixtures::clean_projects(),
                TARKKA,
                in_main_view(|main_view, _, cx| {
                    main_view.select_uncommitted_path("crates/ui/src/root.rs".as_ref(), cx)
                }),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "blame", |window, cx| framed(blamed, window, cx)),
        mock_window::mock("project", "blame_failed", |window, cx| {
            framed_on(
                fixtures::failing_projects(FailingRead::Blame),
                TARKKA,
                blamed,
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
            mock_window::set_file_manager(cx);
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
        mock_window::mock("project", "commit_unsaved", |window, cx| {
            asking_to_save(&[1], ChangesPanel::commit_staged, window, cx)
        }),
        mock_window::mock("project", "commit_unsaved_several", |window, cx| {
            asking_to_save(&[1, 2], ChangesPanel::commit_staged, window, cx)
        }),
        mock_window::mock("project", "stash_unsaved_several", |window, cx| {
            asking_to_save(&[1, 3, 4], ChangesPanel::stash, window, cx)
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
        mock_window::mock("project", "library_source", |window, cx| {
            framed(show_library_source, window, cx)
        }),
        mock_window::mock("project", "library_source_no_path_row", |window, cx| {
            PATH_ROW.set(false, cx);
            framed(show_library_source, window, cx)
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
        // Its conflicts are there to read, and Resolve goes to the conflict screen.
        mock_window::mock("project", "conflicted_file", |window, cx| {
            let setup = |view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>| {
                view.show_panel(Panel::Files, cx);
                (view.main_view).update(cx, |main_view, cx| {
                    main_view.select_uncommitted_path(fixtures::CONFLICTED_SAMPLE.as_ref(), cx)
                });
            };
            framed_on(
                fixtures::stash_conflicts_projects(cx),
                HARBOR,
                setup,
                window,
                cx,
            )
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
        mock_window::mock("files_panel", "ignored_folder_open", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_panel(Panel::Files, cx);
                    (view.files_panel)
                        .update(cx, |panel, cx| panel.open_folder("target/debug", cx));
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
            mock_window::set_file_manager(cx);
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 190., 182.);
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu(
                            Clicked::Folder("crates".into()),
                            at,
                            Some(0),
                            window,
                            cx,
                        )
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "menu_on_file", |window, cx| {
            mock_window::set_file_manager(cx);
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 240., 362.);
                    let path = "crates/components/src/palette.rs";
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu(Clicked::File(path.into()), at, None, window, cx)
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

/// Presses Enter once the name is typed if `create`.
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

/// Reads its changes from `projects` as the app does.
fn reading(projects: Projects, window: &mut Window, cx: &mut App) -> AnyView {
    // A failed read posts a toast, whose timer drains on the notices' clock.
    Notices::global(cx).update(cx, |notices, _| notices.as_of = Some(fixtures::as_of()));
    mock_window::tarkka_on(projects, Some(TARKKA), window, cx).into()
}

/// Takes `x` and `y` in dp.
pub(super) fn at(window: &Window, x: f32, y: f32) -> gpui::Point<gpui::Pixels> {
    let rem = window.rem_size();
    gpui::point(theme::dp(x).to_pixels(rem), theme::dp(y).to_pixels(rem))
}

fn untouched(_: &mut ProjectView, _: &mut Window, _: &mut Context<ProjectView>) {}

/// With `count` at `usize::MAX`, opens every commit's files too.
fn open_tabs(view: &mut ProjectView, count: usize, selected: usize, cx: &mut Context<ProjectView>) {
    let changes = view.worktree.changes(cx);
    (view.main_view).update(cx, |main_view, cx| {
        for index in 0..changes.uncommitted.len().min(count) {
            main_view.select_uncommitted(index, cx);
        }
        if count == usize::MAX {
            for commit in changes.commits.iter() {
                for file in fixtures::commit_files(&commit.sha) {
                    let source = Source::Commit(commit.sha.clone());
                    let path = file.path;
                    main_view.select(FileKey { source, path }, cx);
                }
            }
        }
        main_view.select_uncommitted(selected, cx);
    });
}

/// Goes to where the sample Java file's `Object` is defined, in a file only its language server has.
fn show_library_source(view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>) {
    (view.worktree.projects).update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let editor = view.main_view.update(cx, |main_view, cx| {
        let path = fixtures::SYNTAX_SAMPLE.into();
        let source = Source::Uncommitted;
        main_view.select(FileKey { source, path }, cx);
        main_view.editor().clone()
    });
    let mut asked = false;
    cx.observe_in(&editor, window, move |_, editor, window, cx| {
        // Only a server that's running knows where anything is.
        let analyzed = (editor.read(cx).document().cloned())
            .filter(|document| document.read(cx).language_server().is_some());
        let Some(document) = analyzed.filter(|_| !asked) else {
            return;
        };
        asked = true;
        let definition = document.update(cx, |document, cx| {
            let object = document.text().to_string().find("Object");
            document.definition(object.expect("it's in the sample"), cx)
        });
        editor.update(cx, |_, cx| {
            cx.spawn_in(window, async move |editor, cx| {
                let (key, offset) = definition.await.expect("the sample server knows it");
                editor
                    .update_in(cx, |editor, window, cx| {
                        editor.show_definition(key, offset, window, cx)
                    })
                    .ok();
            })
            .detach()
        });
    })
    .detach();
}

/// Does `then` under Manual saving with a commit message written and the tabs at `typed` typed in.
fn asking_to_save(
    typed: &'static [usize],
    then: fn(&mut ChangesPanel, &mut Window, &mut Context<ChangesPanel>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    SAVE.set(SaveMode::Manual, cx);
    let ask = move |view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>| {
        open_tabs(view, 5, typed[0], cx);
        let panel = view.changes_panel.clone();
        panel.update(cx, |panel, cx| {
            panel.write_message("feat: show the scope in each palette row", window, cx)
        });
        let ask = move |_: &mut MainView, window: &mut Window, cx: &mut Context<MainView>| {
            panel.update(cx, |panel, cx| then(panel, window, cx))
        };
        (view.main_view).update(cx, |main_view, cx| {
            main_view.once_typed_in(typed, ask, window, cx)
        });
    };
    framed_on(fixtures::projects(cx), TARKKA, ask, window, cx)
}

/// Shows the files in one half and `cargo run`'s log in the other.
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

fn framed(
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(fixtures::projects(cx), TARKKA, setup, window, cx)
}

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

fn in_main_view(
    setup: fn(&mut MainView, &mut Window, &mut Context<MainView>),
) -> impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>) {
    move |view, window, cx| {
        (view.main_view).update(cx, |main_view, cx| setup(main_view, window, cx))
    }
}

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

fn blamed(view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>) {
    toggle_blame(view.worktree.scope(), cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.select_uncommitted_path("crates/ui/src/root.rs".as_ref(), cx)
    });
    view.set_editor_mode(Mode::File, cx);
}
