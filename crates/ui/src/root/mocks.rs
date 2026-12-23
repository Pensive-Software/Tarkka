//! The root view's mocks: the first window waiting at launch, the landing screen, a project, and
//! what opens over them: the command palette, the title bar's menus and the trust dialog. Then a
//! terminal and a run's log in the main view.

use std::{path::PathBuf, sync::Arc, time::Duration};

use components::RunAction;
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window};
use mock::Mock;
use model::{
    Operation, Projects, Runs, Terminals,
    fixtures::{self, FakeGit, FakePty, HARBOR, TARKKA, TARKKA_DETACHED},
};
use theme::Theme;

use super::{ButtonMenu, Launch, RunControl, Screen, Tarkka, making::Made};
use crate::{
    mock_window,
    palette::{Tab, TitleMenu},
    popover::PopoverHost,
    project::MainView,
    settings::SettingsView,
    terminal::mocks::{later, sample_runs},
};

impl Tarkka {
    pub(crate) fn settings_view(&self) -> Option<Entity<SettingsView>> {
        Some(self.settings.as_ref()?.view.clone())
    }

    /// Shows zed-industries' `name` cloning into ~/Projects, as if a clone had just started.
    fn show_cloning(&mut self, name: &str, cx: &mut App) {
        let operation = Operation::Clone {
            url: format!("https://github.com/zed-industries/{name}.git"),
            path: PathBuf::from("~/Projects").join(name),
        };
        self.projects
            .update(cx, |projects, _| projects.show_running(operation));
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
}

/// The tarkka project's window on the sample projects.
fn project(window: &mut Window, cx: &mut App) -> AnyView {
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

/// [`project`] with the palette open over it.
fn palette(window: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_palette(Some(Tab::All), window, cx)
    });
    view.into()
}

/// Harbor's window on the worktrees agents left behind, with `menu` open under the title bar on
/// the row at `selected`.
fn title_menu(menu: TitleMenu, selected: usize, window: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::tarkka_on(fixtures::leftover_projects(cx), Some(HARBOR), window, cx);
    let palette = view.update(cx, |tarkka, cx| {
        tarkka.open_menu(menu, window, cx);
        tarkka.palette.clone()
    });
    // After the palette hears its query was cleared, which puts the selection back on top.
    cx.defer(move |cx| palette.update(cx, |palette, _| palette.select(selected)));
    view.into()
}

/// The tarkka project's window, where the title bar's button started the sample shell after a
/// file was opened, and `cargo test` was typed in it. Then `setup` sets it up further.
fn terminal(
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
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

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("root", "empty", |window, cx| {
            crate::declare_settings(cx);
            let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
            #[expect(clippy::disallowed_methods, reason = "the mock draws the whole window")]
            let root = cx.new(|cx| Tarkka::new(projects, None, window, cx));
            root.into()
        }),
        mock_window::mock("root", "launching_slow", |w, cx| {
            // Without the timer that moves it on.
            crate::declare_settings(cx);
            let projects = cx.new(|cx| fixtures::projects(cx));
            let launching = cx.new(|cx| {
                let mut tarkka = Tarkka::blank(projects, w, cx);
                tarkka.screen = Screen::Launching(Launch::Slow);
                tarkka
            });
            launching.into()
        }),
        mock_window::mock("root", "landing", |w, cx| {
            mock_window::tarkka(None, w, cx).into()
        }),
        mock_window::mock("root", "project", project),
        mock_window::fixed("root", "project_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            project(w, cx)
        }),
        mock_window::fixed("root", "project_paper", |w, cx| {
            cx.set_global(Theme::tarkka_paper());
            project(w, cx)
        }),
        mock_window::mock("root", "detached_head", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| {
                tarkka.show_worktree(TARKKA, TARKKA_DETACHED.into(), w, cx)
            });
            view.into()
        }),
        mock_window::mock("root", "trust_asking", |w, cx| {
            mock_window::untrusted(Some(TARKKA), w, cx).into()
        }),
        // The demo configuration, two minutes after it panicked.
        mock_window::mock("root", "run_log", |window, cx| {
            let runs = sample_runs(cx);
            let view = mock_window::tarkka(Some(TARKKA), window, cx);
            view.update(cx, |tarkka, cx| {
                for action in [RunAction::Choose(1), RunAction::Run, RunAction::OpenLog] {
                    tarkka.run_action(action, window, cx);
                }
            });
            later(&runs, "demo", cx);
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
        mock_window::mock("root", "terminal", |w, cx| terminal(|_, _, _| {}, w, cx)),
        // The terminal's tab closed 3 seconds ago, and Undo offered until its shell ends.
        mock_window::mock("root", "terminal_closed", |w, cx| {
            fn close(tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>) {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.close_shown_tab(window, cx));
                Terminals::global(cx).update(cx, |terminals, cx| {
                    terminals.closed_ago(Duration::from_secs(3), cx)
                });
            }
            terminal(close, w, cx)
        }),
        // A second terminal started, and the menu open over it.
        mock_window::mock("root", "terminal_menu", |w, cx| {
            let open_menu = |tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>| {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.open_terminal(window, cx));
                tarkka.open_popover(ButtonMenu::Terminals, window, cx);
            };
            terminal(open_menu, w, cx)
        }),
        mock_window::mock("root", "palette", palette),
        mock_window::fixed("root", "palette_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            palette(w, cx)
        }),
        mock_window::mock("root", "menu_project", |w, cx| {
            title_menu(TitleMenu::Project, 1, w, cx)
        }),
        mock_window::mock("root", "menu_branch", |w, cx| {
            title_menu(TitleMenu::Branch, 0, w, cx)
        }),
        mock_window::mock("root", "menu_worktrees", |w, cx| {
            // On fix/tooltip-clip, which is merged.
            title_menu(TitleMenu::Worktrees, 2, w, cx)
        }),
        mock_window::mock("root", "cloning", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.show_cloning("zed", cx));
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
    ]
}

/// The main view of the project `tarkka` shows.
fn main_view(tarkka: &Tarkka, cx: &App) -> Entity<MainView> {
    let project = tarkka
        .project_view()
        .expect("the window opens on a project");
    project.read(cx).main_view().clone()
}
