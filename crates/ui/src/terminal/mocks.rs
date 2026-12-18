use std::{path::Path, sync::Arc, time::Duration};

use gpui::{AnyView, App, AppContext, Entity, Focusable, Window};
use mock::Mock;
use model::{
    GridSize, Run, RunConfig, RunKind, Runs, Terminals,
    fixtures::{self, FakePty, TARKKA_ROOT},
};
use theme::DensityPreset;

use super::{RunLogView, TerminalView};

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        Mock::new("terminal", "running", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\r", true, window, cx)
        }),
        Mock::new("terminal", "not_focused", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\r", false, window, cx)
        }),
        Mock::new("terminal", "exited", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\rexit\r", true, window, cx)
        }),
        Mock::new("terminal", "failed", |window, cx| {
            shell("~/Projects/gone", "", true, window, cx)
        }),
        Mock::new("terminal", "running_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            shell(TARKKA_ROOT, "cargo test palette\r", true, window, cx)
        }),
        Mock::new("terminal", "log_running", |_, cx| log("cargo run", cx)),
        Mock::new("terminal", "log_failed", |_, cx| {
            log("cargo run --features demo", cx)
        }),
        Mock::new("terminal", "log_exited", |_, cx| {
            log("echo Built the release in target/release", cx)
        }),
        Mock::new("terminal", "log_running_dense", |_, cx| {
            cx.set_global(DensityPreset::Dense.density());
            log("cargo run", cx)
        }),
    ]
    .into_iter()
    .map(|mock| mock.size(1100., 560.))
    .collect()
}

/// A terminal on the sample shell in `folder`, with `typed` typed into it.
fn shell(folder: &str, typed: &str, focused: bool, window: &mut Window, cx: &mut App) -> AnyView {
    let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
    let size = GridSize { rows: 24, cols: 80 };
    let terminal = terminals
        .update(cx, |terminals, cx| {
            terminals.open(Path::new(folder), size, cx)
        })
        .expect("the sample shell is available");
    terminal.update(cx, |terminal, cx| terminal.write(typed.as_bytes(), cx));
    let view = cx.new(|cx| TerminalView::new(terminal, window, cx));
    if focused {
        window.focus(&view.focus_handle(cx), cx);
    }
    view.into()
}

/// The log of the sample's tarkka configuration running `command`.
fn log(command: &str, cx: &mut App) -> AnyView {
    let runs = sample_run(command, cx);
    let terminal = runs
        .read(cx)
        .get(Path::new(TARKKA_ROOT), RunKind::Project, "tarkka")
        .map(Run::terminal);
    let terminal = terminal.expect("the sample shell is available").clone();
    cx.new(|cx| {
        RunLogView::new(
            TARKKA_ROOT.into(),
            RunKind::Project,
            "tarkka".into(),
            terminal,
            cx,
        )
    })
    .into()
}

/// Runs `command` as the sample's tarkka configuration on the sample shell.
pub(crate) fn sample_run(command: &str, cx: &mut App) -> Entity<Runs> {
    let runs = sample_runs(cx);
    let config = RunConfig {
        name: "tarkka".into(),
        command: command.into(),
        kind: RunKind::Project,
    };
    runs.update(cx, |runs, cx| runs.run(Path::new(TARKKA_ROOT), &config, cx));
    later(&runs, "tarkka", cx);
    runs
}

/// Runs on the sample shell, on the samples' clock.
pub(crate) fn sample_runs(cx: &mut App) -> Entity<Runs> {
    let runs = cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))));
    runs.update(cx, |runs, _| runs.as_of = Some(fixtures::as_of()));
    Runs::set_global(runs.clone(), cx);
    runs
}

/// Moves the clock of `runs` on, to show the run of the configuration named `name` in the tarkka
/// sample 42 seconds after it started, or two minutes after it ended.
pub(crate) fn later(runs: &Entity<Runs>, name: &'static str, cx: &mut App) {
    runs.update(cx, |runs, _| {
        runs.as_of = Some(fixtures::as_of() + Duration::from_secs(42))
    });
    cx.observe(runs, move |runs, cx| {
        let run = runs
            .read(cx)
            .get(Path::new(TARKKA_ROOT), RunKind::Project, name);
        if let Some(ended) = run.and_then(Run::ended) {
            runs.update(cx, |runs, _| {
                runs.as_of = Some(ended + Duration::from_secs(120))
            });
        }
    })
    .detach();
}
