//! The settings view's mocks: a window on the sample project with Settings open.

use std::{path::Path, sync::Arc};

use gpui::{AnyView, App, Context, Entity, Window};
use mock::Mock;
use model::{
    ProjectId, RunKind,
    fixtures::{self, SAMPLE_PROJECT_THEME, TARKKA, TARKKA_ROOT},
};
use settings::{Scope, Settings};
use theme::DensityPreset;

use super::{Place, SettingsView, Spot};
use crate::{mock_window, plugins, root::Tarkka, run_configs};

/// The Command palette category, second on the rail, with three pages.
const PALETTE: usize = 1;
/// The Files category, whose first page has the most settings.
const FILES: usize = 4;
/// The Git category's Branches page, whose base branch only a project's settings list.
const GIT: Spot = Spot {
    category: 5,
    page: 0,
};

/// A window on tarkka with Settings open, set up by `setup`.
fn window(
    setup: fn(&mut SettingsView, &mut Context<SettingsView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    window_on(Some(TARKKA), setup, window, cx)
}

fn window_on(
    project: Option<ProjectId>,
    setup: fn(&mut SettingsView, &mut Context<SettingsView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let view = mock_window::tarkka(project, window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_settings(window, cx);
        if let Some(settings) = tarkka.settings_view() {
            settings.update(cx, setup);
        }
    });
    view.into()
}

/// The user's own run configurations for tarkka, beside the project's three.
const LOCAL_RUNS: &str = "[[run]]\nname = \"trace\"\ncommand = \"RUST_LOG=debug cargo run\"\n\n[[run]]\nname = \"docs\"\ncommand = \"mdbook serve docs\"\n";

/// `view` with Settings open on Run, with the local row at `open` opened and `typed` into, when
/// given.
fn run(
    view: Entity<Tarkka>,
    open: Option<(usize, (&str, &str))>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    Settings::load_project(TARKKA, LOCAL_RUNS, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_settings_at(Place::Category(&run_configs::CATEGORY), window, cx);
        let local = tarkka
            .settings_view()
            .and_then(|settings| settings.read(cx).run_configs_view(RunKind::Local));
        if let (Some(local), Some((row, typed))) = (local, open) {
            local.update(cx, |local, cx| local.typed(row, typed, window, cx));
        }
    });
    view.into()
}

/// A window on tarkka with Settings open on Plugins, which lists the sample plugin, with
/// `settings` loaded.
fn plugins(settings: &str, window: &mut Window, cx: &mut App) -> AnyView {
    plugins_from(plugins::SamplePlugins::default(), settings, window, cx)
}

/// Settings open on what the user can choose for the sample plugin's server, with `chosen` in its
/// table, and the field to add to its classpath open when `adding`.
fn options(chosen: &str, adding: bool, window: &mut Window, cx: &mut App) -> AnyView {
    let sample = plugins::SamplePlugins::with_options();
    let settings = format!("[plugins.soopy-java.servers.soopy-java]\n{chosen}");
    let view = plugins_from(sample, &settings, window, cx);
    let tarkka = view.clone().downcast::<Tarkka>().ok();
    let settings = tarkka.and_then(|tarkka| tarkka.read(cx).settings_view());
    if let Some(settings) = settings {
        settings.update(cx, |settings, cx| {
            let (key, scope) = (SERVER_CLASSPATH, Scope::Everywhere);
            settings.jump_to_place(Place::Setting { key, scope }, cx);
            if let Some(setting) = cx.global::<Settings>().find(key).filter(|_| adding) {
                settings.open_field(setting, scope, window, cx);
            }
        });
    }
    view
}

/// Something for each of the sample plugin's options.
const CHOSEN: &str = r#"jdk = "/usr/lib/jvm/java-21-openjdk"
excluded = ["generated", "node_modules"]
classpath = ["libs/annotations.jar", "/home/sam/src/clients/northwind/tooling/out/production/classes"]
"#;

/// The setting for the sample plugin's option that lends files.
const SERVER_CLASSPATH: &str = "plugins.soopy-java.servers.soopy-java.classpath";

fn plugins_from(
    sample: plugins::SamplePlugins,
    settings: &str,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    // Before the window declares the sample servers'.
    plugins::declare_settings(Arc::new(sample), cx);
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    Settings::load(settings, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_settings_at(Place::Category(&plugins::CATEGORY), window, cx);
    });
    view.into()
}

/// Settings open on Run, in a project whose package.json holds `package`.
fn run_scripts(package: &str, window: &mut Window, cx: &mut App) -> AnyView {
    let projects = fixtures::packaged_projects(package, cx);
    let view = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    run(view, None, window, cx)
}

fn in_project(view: &mut SettingsView, cx: &mut Context<SettingsView>) {
    view.show_scope(Scope::Project(TARKKA), cx);
}

/// Gives the project a name too long for its half of the scope switch.
fn long_name(view: &mut SettingsView, cx: &mut Context<SettingsView>) {
    view.project = Some((TARKKA, "lighthouse-keeper-weather-station".into()));
    cx.notify();
}

fn untouched(_: &mut SettingsView, _: &mut Context<SettingsView>) {}

impl SettingsView {
    fn search_in(&mut self, category: usize, query: &str, cx: &mut Context<Self>) {
        self.current = Spot { category, page: 0 };
        self.search
            .update(cx, |input, cx| input.set_text(query.to_string(), cx));
    }
}

/// Settings open on the sample servers' second Java plugin, which has options, with `settings`
/// loaded.
fn java_next(settings: &str, w: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::tarkka(Some(TARKKA), w, cx);
    // After the window declares them, so the file's values are kept.
    Settings::load(settings, cx);
    let place = Place::Setting {
        key: "plugins.sample-java-next.enabled",
        scope: Scope::Everywhere,
    };
    view.update(cx, |tarkka, cx| tarkka.open_settings_at(place, w, cx));
    view.into()
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("settings", "appearance", |w, cx| window(untouched, w, cx)),
        mock_window::mock("settings", "without_project", |w, cx| {
            window_on(None, untouched, w, cx)
        }),
        mock_window::mock("settings", "run_editing", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            run(
                view,
                Some((0, ("trace", "RUST_LOG=trace cargo run"))),
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "run_untrusted", |w, cx| {
            let view = mock_window::untrusted(Some(TARKKA), w, cx);
            run(view, None, w, cx)
        }),
        mock_window::mock("settings", "run_scripts", |w, cx| {
            let scripts = r#"{ "scripts": { "dev": "vite --host", "build": "tsc -b && vite build", "test": "vitest run" } }"#;
            run_scripts(scripts, w, cx)
        }),
        mock_window::mock("settings", "run_scripts_invalid", |w, cx| {
            run_scripts(r#"{ "scripts": {"#, w, cx)
        }),
        mock_window::mock("settings", "names_hidden", |w, cx| {
            window(
                |view, cx| {
                    view.names = false;
                    cx.notify();
                },
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "reading_a_setting", |w, cx| {
            window(
                |view, cx| {
                    view.jump_to(
                        Spot {
                            category: FILES,
                            page: 0,
                        },
                        Some(3),
                        cx,
                    )
                },
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "search", |w, cx| {
            window(|view, cx| view.search_in(PALETTE, "show", cx), w, cx)
        }),
        mock_window::mock("settings", "no_results", |w, cx| {
            window(|view, cx| view.search_in(PALETTE, "qwerty", cx), w, cx)
        }),
        mock_window::mock("settings", "project_theme", |w, cx| {
            mock_window::set_file_manager(cx);
            let theme = ("team-dusk".to_string(), SAMPLE_PROJECT_THEME.to_string());
            let folder = Path::new(TARKKA_ROOT).join(model::PROJECT_THEMES);
            cx.default_global::<theme::UserThemes>().load_project(
                TARKKA,
                "tarkka".into(),
                [theme],
                folder,
            );
            Settings::load_project(TARKKA, "theme = \"project/team-dusk\"\n", cx);
            theme::apply(cx);
            window(in_project, w, cx)
        }),
        mock_window::mock("settings", "project_base_branch", |w, cx| {
            window(
                |view, cx| {
                    in_project(view, cx);
                    view.jump_to(GIT, None, cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "long_project_name", |w, cx| {
            window(long_name, w, cx)
        }),
        mock_window::mock("settings", "long_project_name_selected", |w, cx| {
            window(
                |view, cx| {
                    long_name(view, cx);
                    in_project(view, cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "plugins", |w, cx| plugins("", w, cx)),
        mock_window::mock("settings", "plugins_options", |w, cx| {
            options("", false, w, cx)
        }),
        mock_window::mock("settings", "plugins_options_chosen", |w, cx| {
            options(CHOSEN, true, w, cx)
        }),
        mock_window::mock("settings", "plugins_folder_off", |w, cx| {
            plugins(
                "[plugins.soopy-java.folders]\nmaven-repository = false\n",
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "plugins_trusted", |w, cx| {
            let trusted = format!(
                "[plugins.soopy-java.trusted]\n{} = true\n",
                plugins::SamplePlugins::FINGERPRINT
            );
            plugins(&trusted, w, cx)
        }),
        mock_window::mock("settings", "long_project_name_notice", |w, cx| {
            window(
                |view, cx| {
                    long_name(view, cx);
                    view.jump_to_place(Place::Category(&run_configs::CATEGORY), cx);
                },
                w,
                cx,
            )
        }),
        mock_window::mock("settings", "plugins_server_options", |w, cx| {
            java_next("languages.java.server = \"sample-java-next\"\n", w, cx)
        }),
        mock_window::mock("settings", "plugins_off", |w, cx| {
            java_next("plugins.sample-java-next.enabled = false\n", w, cx)
        }),
        mock_window::fixed("settings", "dense", |w, cx| {
            cx.set_global(DensityPreset::Dense.density());
            window(untouched, w, cx)
        }),
        mock_window::fixed("settings", "light", |w, cx| {
            Settings::load("theme = \"tarkka-light\"\n", cx);
            theme::apply(cx);
            window(untouched, w, cx)
        }),
    ]
}
