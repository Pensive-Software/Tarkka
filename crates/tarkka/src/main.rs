// A console app opens a console window when it starts from the Start menu. Debug builds stay one,
// so `cargo run` can print.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backends;
#[cfg(not(feature = "demo"))]
mod cache_folder;
mod config_sync;
#[cfg(feature = "demo")]
mod demo;
mod desktop;
#[cfg(all(feature = "demo", not(target_family = "wasm")))]
mod mock_thumbnails;
mod project_files;
mod trust_sync;

use gpui::{App, AppContext};
use model::{Projects, PullRequestLists, Runs, Terminals, Updates};

#[cfg(all(target_family = "wasm", not(feature = "demo")))]
compile_error!("the browser build is a demo build: build it with `--features demo`");

fn main() {
    // Each plugin server and each SVG gets a process of its own, which is this executable.
    #[cfg(not(target_family = "wasm"))]
    if let Some(flag) = std::env::args_os().nth(1) {
        if flag == lsp::PLUGIN_HOST_FLAG {
            std::process::exit(lsp::run_plugin_host());
        }
        if flag == svg::HELPER_FLAG {
            svg::run_helper();
        }
    }
    #[cfg(not(any(target_family = "wasm", feature = "demo")))]
    update::answer_installer();
    #[cfg(any(not(target_family = "wasm"), feature = "web-grammars"))]
    grammars::install();
    #[cfg(target_family = "wasm")]
    {
        gpui_platform::web_init();
        // Debug builds log each shader wgpu compiles, which buries the warnings.
        log::set_max_level(log::LevelFilter::Info);
    }
    #[cfg(feature = "demo")]
    let demo = demo::Options::read().unwrap_or_else(|problem| demo::stop(&problem));
    let backends::Startup {
        projects,
        paths,
        recent,
        config,
        language_servers,
        pty,
        updates,
        forge,
        settings,
    } = backends::startup();

    gpui_platform::application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            theme::init(cx);
            ui::init(cx);
            #[cfg(not(target_family = "wasm"))]
            cx.set_global(model::SvgDrawer(svg::draw));
            settings(cx);
            ui::declare_plugin_settings(language_servers.clone(), cx);
            if pty.is_some() {
                ui::declare_terminal_settings(cx);
            }
            if updates.is_some() {
                ui::declare_update_settings(cx);
            }
            #[cfg(all(feature = "demo", not(target_family = "wasm")))]
            mock_thumbnails::start(cx);
            let projects = cx.new(|cx| projects(cx));
            let runs = cx.new(|_| Runs::new(pty.clone()));
            Runs::set_global(runs, cx);
            let terminals = cx.new(|_| Terminals::new(pty));
            Terminals::set_global(terminals, cx);
            let updates = cx.new(|_| Updates::new(updates));
            Updates::set_global(updates, cx);
            let lists = cx.new(|_| PullRequestLists::new(forge));
            PullRequestLists::set_global(lists, cx);
            Projects::end_processes_with_worktrees(&projects, cx);
            match config {
                Some(config) => config_sync::init(config, projects.clone(), cx),
                // With nowhere to keep it, the list starts empty each launch.
                None => {
                    projects.update(cx, |projects, cx| {
                        projects.set_trusted_repositories(Default::default(), cx)
                    });
                    ui::start_plugins(cx);
                }
            }
            let desktop = cx.background_executor().spawn(async { desktop::read() });
            cx.spawn(async move |cx| {
                let desktop = desktop.await;
                cx.update(|cx| cx.set_global(desktop));
            })
            .detach();

            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            ui::save_on_quit(projects.clone(), cx);
            ui::follow_base_branches(projects.clone(), cx);
            ui::follow_merge_commits(projects.clone(), cx);
            ui::follow_language_servers(projects.clone(), cx);
            ui::check_for_updates(cx);
            projects.update(cx, |projects, cx| {
                projects.set_language_servers(language_servers, cx)
            });
            let opening = projects.update(cx, |projects, cx| projects.launch(recent, paths, cx));
            // The demo opens on its sample projects, which it already has.
            #[cfg(feature = "demo")]
            {
                drop(opening);
                ui::open_demo_window(projects, demo.mock.as_deref(), demo.size, cx)
                    .expect("the demo's options name a mock that exists");
            }
            #[cfg(not(feature = "demo"))]
            ui::open_window(projects, opening, cx);
            cx.activate(true);
        });
}
