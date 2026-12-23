//! The root view's mocks: the first window waiting at launch, the landing screen, a project, and
//! the command palette, the title bar's menus and the trust dialog over them, and a terminal in
//! the main view.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use components::RunAction;
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window};
use mock::Mock;
use model::{
    Notice, Operation, ProjectId, Projects, Runs, Terminals,
    fixtures::{self, FakeGit, FakePty, HARBOR, TARKKA},
};
use theme::{DensityPreset, Theme};

use super::{ButtonMenu, Launch, RunControl, Screen, Tarkka, making::Made};
use crate::{
    mock_window,
    palette::{Keyword, PaletteView, Tab, TitleMenu},
    popover::PopoverHost,
    project::{
        MainView,
        tab_options::{TABS, TabsMode},
    },
    settings::SettingsView,
    terminal::mocks::{later, sample_runs},
};

impl Tarkka {
    pub(crate) fn settings_view(&self) -> Option<Entity<SettingsView>> {
        Some(self.settings.as_ref()?.view.clone())
    }

    /// Shows `name` cloning, as if a clone had just started.
    fn show_cloning(&mut self, name: &str, cx: &mut App) {
        let operation = clone_of(name);
        self.projects
            .update(cx, |projects, _| projects.show_running(operation));
    }

    /// Shows `name` cloning when another clone was just asked for.
    fn show_cloning_asked_again(&mut self, name: &str, cx: &mut App) {
        self.show_cloning(name, cx);
        let notice = Notice::hint(format!("Already cloning {name}"));
        self.made_notice.show_lasting(Made::Clone, notice);
    }

    /// Shows `name` cloned, as if the clone had just finished.
    fn show_cloned(&mut self, name: &str) {
        let notice = clone_of(name).done();
        self.made_notice.show_lasting(Made::Clone, notice);
    }

    /// Shows Git refusing to clone `url` with `error`, as if it just had.
    fn show_clone_failed(&mut self, url: &str, error: &str) {
        // Only the URL shows in the notice.
        let operation = Operation::Clone {
            url: url.into(),
            path: PathBuf::new(),
        };
        let notice = operation.failed(&anyhow::anyhow!(error.to_owned()));
        self.made_notice.show_lasting(Made::Clone, notice);
    }

    /// Shows Git refusing to make a repository at `path` with `error`, as if it just had.
    fn show_create_failed(&mut self, path: &Path, error: &str) {
        let operation = Operation::Create { path: path.into() };
        let notice = operation.failed(&anyhow::anyhow!(error.to_owned()));
        self.made_notice.show_lasting(Made::New, notice);
    }
}

/// A clone of zed-industries' `name` into ~/Projects.
fn clone_of(name: &str) -> Operation {
    Operation::Clone {
        url: format!("https://github.com/zed-industries/{name}.git"),
        path: PathBuf::from("~/Projects").join(name),
    }
}

/// Makes ~ the home folder, where the samples live, so the Projects folder is beside them.
fn home_with_the_samples(cx: &mut App) {
    cx.set_global(model::Desktop {
        home: Some("~".into()),
        ..model::Desktop::default()
    });
}

/// A window on the sample projects, with the palette open on `tab` and set up by `setup`.
fn window(
    project: Option<ProjectId>,
    tab: Option<Tab>,
    setup: fn(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let view = mock_window::tarkka(project, window, cx);
    view.update(cx, |tarkka, cx| {
        if let Some(tab) = tab {
            tarkka.open_palette(Some(tab), window, cx);
        }
        tarkka.palette.update(cx, setup);
    });
    view.into()
}

fn untouched(_: &mut PaletteView, _: &mut Context<PaletteView>) {}

/// The tarkka project's window on `projects`, with the palette open on `stash:` and set up by
/// `setup`.
fn stashes(
    projects: Projects,
    setup: fn(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let view = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    let palette = view.update(cx, |tarkka, cx| {
        tarkka.open_palette_scoped(Keyword::Stash, window, cx);
        tarkka.palette.clone()
    });
    // After the palette hears its query was cleared, which takes back a question.
    cx.defer(move |cx| palette.update(cx, setup));
    view.into()
}

/// Harbor's window on the worktrees agents left behind, with the palette open on `worktree:`
/// and set up by `setup`.
fn worktrees(
    setup: fn(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let view = mock_window::tarkka_on(fixtures::leftover_projects(cx), Some(HARBOR), window, cx);
    let palette = view.update(cx, |tarkka, cx| {
        tarkka.open_palette_scoped(Keyword::Worktree, window, cx);
        tarkka.palette.clone()
    });
    // After the palette hears its query was cleared, which puts the selection back on top.
    cx.defer(move |cx| palette.update(cx, setup));
    view.into()
}

/// Harbor's window on the worktrees agents left behind, with `menu` open under the title bar and
/// set up by `setup`.
fn title_menu(
    menu: TitleMenu,
    setup: fn(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let view = mock_window::tarkka_on(fixtures::leftover_projects(cx), Some(HARBOR), window, cx);
    let palette = view.update(cx, |tarkka, cx| {
        tarkka.open_menu(menu, window, cx);
        tarkka.palette.clone()
    });
    // After the palette hears its query was cleared, which puts the selection back on top.
    cx.defer(move |cx| palette.update(cx, setup));
    view.into()
}

/// The tarkka project's window under the `mode` Tabs setting, where the title bar's button
/// started the sample shell after a file was opened, and `cargo test` was typed in it. Then
/// `setup` sets it up further.
fn terminal(
    mode: TabsMode,
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    TABS.set(mode, cx);
    let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
    Terminals::set_global(terminals, cx);
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        main_view(tarkka, cx).update(cx, |main_view, cx| {
            main_view.select_uncommitted(1, cx);
            main_view.show_last_terminal(window, cx);
            if let Some(terminal) = main_view.shown_terminal(cx) {
                terminal.update(cx, |terminal, cx| {
                    terminal.write(b"cargo test palette\r", cx)
                });
            }
        });
        setup(tarkka, window, cx);
    });
    view.into()
}

/// The tarkka project's window with the configuration at `choice` run in the sample shell, seen 42
/// seconds into its run or two minutes after it ended.
fn running(choice: usize, window: &mut Window, cx: &mut App) -> Entity<Tarkka> {
    let runs = sample_runs(cx);
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.run_action(RunAction::Choose(choice), window, cx);
        tarkka.run_action(RunAction::Run, window, cx);
    });
    later(&runs, ["tarkka", "demo"][choice], cx);
    view
}

/// The first window waiting at `launch`, without the timer that moves it on.
fn launching(launch: Launch, window: &mut Window, cx: &mut App) -> AnyView {
    crate::declare_settings(cx);
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    cx.new(|cx| {
        let mut tarkka = Tarkka::blank(projects, window, cx);
        tarkka.screen = Screen::Launching(launch);
        tarkka
    })
    .into()
}

/// A window on the tarkka sample with no repository trusted, after Not now if `not_now`.
fn untrusted(not_now: bool, window: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::untrusted(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, _| {
        if let Some(shown) = tarkka.screen.project_mut() {
            shown.not_now = not_now;
        }
    });
    view.into()
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("root", "empty", |window, cx| {
            crate::declare_settings(cx);
            let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
            #[expect(clippy::disallowed_methods, reason = "the mock draws the whole window")]
            let root = cx.new(|cx| Tarkka::new(projects, None, window, cx));
            root.into()
        }),
        mock_window::mock("root", "launching", |w, cx| {
            launching(Launch::Waiting, w, cx)
        }),
        mock_window::mock("root", "launching_slow", |w, cx| {
            launching(Launch::Slow, w, cx)
        }),
        mock_window::mock("root", "landing", |w, cx| {
            window(None, None, untouched, w, cx)
        }),
        mock_window::mock("root", "landing_typing", |w, cx| {
            window(
                None,
                None,
                |palette, cx| palette.set_query("gui", cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "project", |w, cx| {
            window(Some(TARKKA), None, untouched, w, cx)
        }),
        mock_window::fixed("root", "project_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            window(Some(TARKKA), None, untouched, w, cx)
        }),
        mock_window::fixed("root", "project_paper", |w, cx| {
            cx.set_global(Theme::tarkka_paper());
            window(Some(TARKKA), None, untouched, w, cx)
        }),
        mock_window::mock("root", "trust_asking", |w, cx| untrusted(false, w, cx)),
        mock_window::fixed("root", "trust_asking_dense", |w, cx| {
            cx.set_global(DensityPreset::Dense.density());
            untrusted(false, w, cx)
        }),
        mock_window::mock("root", "trust_not_now", |w, cx| untrusted(true, w, cx)),
        // The tarkka configuration running for 42 seconds.
        mock_window::mock("root", "run_running", |w, cx| running(0, w, cx).into()),
        // The demo configuration, which panics.
        mock_window::mock("root", "run_failed", |w, cx| running(1, w, cx).into()),
        mock_window::mock("root", "run_log", |window, cx| {
            let view = running(1, window, cx);
            view.update(cx, |tarkka, cx| {
                tarkka.run_action(RunAction::OpenLog, window, cx)
            });
            view.into()
        }),
        mock_window::mock("root", "run_needs_desktop", |w, cx| {
            let runs = cx.new(|_| Runs::new(None));
            Runs::set_global(runs, cx);
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.run_action(RunAction::Run, w, cx));
            view.update(cx, |tarkka, _| {
                let notice = tarkka.run_notice.on(RunControl).cloned();
                tarkka.run_notice.show_lasting(RunControl, notice.unwrap());
            });
            view.into()
        }),
        mock_window::mock("root", "terminal", |w, cx| {
            terminal(TabsMode::PerFile, |_, _, _| {}, w, cx)
        }),
        mock_window::mock("root", "terminal_tabs_off", |w, cx| {
            terminal(TabsMode::Off, |_, _, _| {}, w, cx)
        }),
        // A file opened after the terminal, which keeps running in its tab.
        mock_window::mock("root", "terminal_then_file", |w, cx| {
            let open_file = |tarkka: &mut Tarkka, _: &mut Window, cx: &mut Context<Tarkka>| {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.select_uncommitted(2, cx));
            };
            terminal(TabsMode::PerFile, open_file, w, cx)
        }),
        // The terminal's tab closed 3 seconds ago, and Undo offered until its shell ends.
        mock_window::mock("root", "terminal_closed", |w, cx| {
            fn close(tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>) {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.close_shown_tab(window, cx));
                Terminals::global(cx).update(cx, |terminals, cx| {
                    terminals.closed_ago(Duration::from_secs(3), cx)
                });
            }
            terminal(TabsMode::PerFile, close, w, cx)
        }),
        // A second terminal started, and the menu open over it.
        mock_window::mock("root", "terminal_menu", |w, cx| {
            let open_menu = |tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>| {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.open_terminal(window, cx));
                tarkka.open_popover(ButtonMenu::Terminals, window, cx);
            };
            terminal(TabsMode::PerFile, open_menu, w, cx)
        }),
        mock_window::mock("root", "palette", |w, cx| {
            window(Some(TARKKA), Some(Tab::All), untouched, w, cx)
        }),
        mock_window::fixed("root", "palette_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            window(Some(TARKKA), Some(Tab::All), untouched, w, cx)
        }),
        mock_window::fixed("root", "palette_paper", |w, cx| {
            cx.set_global(Theme::tarkka_paper());
            window(Some(TARKKA), Some(Tab::All), untouched, w, cx)
        }),
        mock_window::mock("root", "active", |w, cx| {
            window(Some(TARKKA), Some(Tab::Active), untouched, w, cx)
        }),
        mock_window::mock("root", "commands", |w, cx| {
            window(Some(TARKKA), Some(Tab::Commands), untouched, w, cx)
        }),
        mock_window::mock("root", "stashes", |w, cx| {
            stashes(fixtures::stashed_projects(|_| {}, cx), untouched, w, cx)
        }),
        mock_window::mock("root", "stashes_asking", |w, cx| {
            let asking = |palette: &mut PaletteView, cx: &mut Context<_>| palette.delete_row(1, cx);
            stashes(fixtures::stashed_projects(|_| {}, cx), asking, w, cx)
        }),
        mock_window::fixed("root", "stashes_dense", |w, cx| {
            cx.set_global(DensityPreset::Dense.density());
            stashes(fixtures::stashed_projects(|_| {}, cx), untouched, w, cx)
        }),
        mock_window::mock("root", "no_stashes", |w, cx| {
            stashes(fixtures::projects(cx), untouched, w, cx)
        }),
        mock_window::mock("root", "scoped", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::Project(Some(HARBOR))), cx);
                    palette.set_query("fix", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "new_worktree", |w, cx| {
            window(
                Some(HARBOR),
                Some(Tab::All),
                |palette, cx| palette.set_keyword(Some(Keyword::Worktree), cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "new_worktree_typing", |w, cx| {
            window(
                Some(HARBOR),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::Worktree), cx);
                    palette.set_query("fix/res", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "worktrees", |w, cx| {
            // On fix/tooltip-clip, which is merged.
            worktrees(|palette, _| palette.select(2), w, cx)
        }),
        mock_window::fixed("root", "worktrees_dense", |w, cx| {
            cx.set_global(DensityPreset::Dense.density());
            worktrees(|palette, _| palette.select(2), w, cx)
        }),
        mock_window::mock("root", "worktree_asking", |w, cx| {
            // agent/settings-search has uncommitted files.
            worktrees(|palette, cx| palette.delete_row(1, cx), w, cx)
        }),
        mock_window::mock("root", "branch_asking", |w, cx| {
            // hotfix/1.8.2, after the six worktrees, has commits master lacks.
            worktrees(|palette, cx| palette.delete_row(9, cx), w, cx)
        }),
        mock_window::mock("root", "menu_project", |w, cx| {
            title_menu(TitleMenu::Project, |palette, _| palette.select(1), w, cx)
        }),
        mock_window::mock("root", "menu_branch", |w, cx| {
            title_menu(TitleMenu::Branch, untouched, w, cx)
        }),
        mock_window::mock("root", "menu_branch_typing", |w, cx| {
            title_menu(
                TitleMenu::Branch,
                |palette, cx| palette.set_query("fix", cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "menu_branch_no_match", |w, cx| {
            let typed = |palette: &mut PaletteView, cx: &mut Context<PaletteView>| {
                palette.set_query("release/2", cx)
            };
            title_menu(TitleMenu::Branch, typed, w, cx)
        }),
        mock_window::mock("root", "menu_worktrees", |w, cx| {
            // On fix/tooltip-clip, which is merged.
            title_menu(TitleMenu::Worktrees, |palette, _| palette.select(2), w, cx)
        }),
        mock_window::mock("root", "menu_worktree_asking", |w, cx| {
            // agent/settings-search has uncommitted files.
            let ask = |palette: &mut PaletteView, cx: &mut Context<PaletteView>| {
                palette.delete_row(1, cx)
            };
            title_menu(TitleMenu::Worktrees, ask, w, cx)
        }),
        mock_window::mock("root", "worktree_deleting", |w, cx| {
            // agent/settings-search, asked about and confirmed, while Git deletes it.
            worktrees(|palette, cx| palette.show_deleting(1, cx), w, cx)
        }),
        mock_window::mock("root", "worktree_gone", |w, cx| {
            let view = mock_window::tarkka(Some(HARBOR), w, cx);
            view.update(cx, |tarkka, cx| {
                // As another window deleting it leaves this one.
                let gone = std::path::Path::new("~/code/harbor-wt/tooltip-clip");
                tarkka.show_worktree(HARBOR, gone.into(), w, cx);
                (tarkka.projects).update(cx, |projects, _| projects.forget_worktree(HARBOR, gone));
                tarkka.leave_deleted_worktree(w, cx);
            });
            view.into()
        }),
        mock_window::mock("root", "merge", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::Merge), cx);
                    palette.set_query("mas", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "merge_stopped", |w, cx| {
            let view = mock_window::tarkka(Some(HARBOR), w, cx);
            view.update(cx, |tarkka, cx| {
                if let Some(project) = tarkka.project_view() {
                    project.update(cx, |project, cx| project.merge_stopped(cx));
                }
            });
            view.into()
        }),
        mock_window::mock("root", "merging_commands", |w, cx| {
            window(Some(HARBOR), Some(Tab::Commands), untouched, w, cx)
        }),
        mock_window::mock("root", "no_results", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::Project(Some(HARBOR))), cx);
                    palette.set_query("qwerty", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "clone", |w, cx| {
            home_with_the_samples(cx);
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_query("https://github.com/zed-industries/zed.git", cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "clone_keyword", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_keyword(Some(Keyword::Clone), cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "cloning", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.show_cloning("zed", cx));
            view.into()
        }),
        mock_window::mock("root", "clone_asked_again", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.show_cloning_asked_again("zed", cx));
            view.into()
        }),
        mock_window::mock("root", "cloned", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, _| tarkka.show_cloned("zed"));
            view.into()
        }),
        mock_window::mock("root", "clone_failed", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            let error = "`git clone --quiet -- https://github.com/zed-industries/zed.git \
                ~/Projects/zed` failed in ~/Projects: fatal: could not read Username for \
                'https://github.com': terminal prompts disabled";
            let url = "https://github.com/zed-industries/zed.git";
            view.update(cx, |tarkka, _| tarkka.show_clone_failed(url, error));
            view.into()
        }),
        mock_window::mock("root", "new_keyword", |w, cx| {
            home_with_the_samples(cx);
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_keyword(Some(Keyword::New), cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "new_named", |w, cx| {
            home_with_the_samples(cx);
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::New), cx);
                    palette.set_query("lantern-docs", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "line_keyword", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_keyword(Some(Keyword::Line), cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "line_typed", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| {
                    palette.set_keyword(Some(Keyword::Line), cx);
                    palette.set_query("16", cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("root", "create_failed", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            let path = std::path::Path::new("~/Projects/lantern-docs");
            let error = "~/Projects/lantern-docs already has files in it";
            view.update(cx, |tarkka, _| tarkka.show_create_failed(path, error));
            view.into()
        }),
        mock_window::mock("root", "settings", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_keyword(Some(Keyword::Setting), cx),
                w,
                cx,
            )
        }),
        mock_window::mock("root", "find_settings", |w, cx| {
            window(
                Some(TARKKA),
                Some(Tab::All),
                |palette, cx| palette.set_query("sett", cx),
                w,
                cx,
            )
        }),
    ]
}

/// The main view of the project `tarkka` shows.
fn main_view(tarkka: &Tarkka, cx: &App) -> Entity<MainView> {
    let project = tarkka
        .project_view()
        .expect("the window opens on a project");
    project.read(cx).main_view().clone()
}
