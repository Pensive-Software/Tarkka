use gpui::TestAppContext;

use super::*;
use crate::fixtures::{FakePty, TARKKA_ROOT};

fn runs(cx: &mut TestAppContext) -> Entity<Runs> {
    cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))))
}

fn config(name: &str, command: &str) -> RunConfig {
    RunConfig {
        name: name.into(),
        command: command.into(),
        kind: RunKind::Project,
        script: None,
    }
}

fn run(runs: &Entity<Runs>, config: &RunConfig, cx: &mut TestAppContext) {
    runs.update(cx, |runs, cx| {
        runs.run(Path::new(TARKKA_ROOT), config, None, cx)
    });
    cx.run_until_parked();
}

fn status(runs: &Entity<Runs>, name: &str, cx: &mut TestAppContext) -> Option<RunStatus> {
    runs.read_with(cx, |runs, _| {
        Some(
            runs.get(Path::new(TARKKA_ROOT), RunKind::Project, name)?
                .status(),
        )
    })
}

fn terminal(runs: &Entity<Runs>, name: &str, cx: &mut TestAppContext) -> Entity<Terminal> {
    runs.read_with(cx, |runs, _| {
        let run = runs
            .get(Path::new(TARKKA_ROOT), RunKind::Project, name)
            .unwrap();
        run.terminal().clone()
    })
}

#[gpui::test]
fn a_run_fails_only_when_it_exits_without_success_on_its_own(cx: &mut TestAppContext) {
    let runs = runs(cx);
    run(&runs, &config("echo", "echo hi"), cx);
    assert_eq!(status(&runs, "echo", cx), Some(RunStatus::Ended));
    run(&runs, &config("demo", "cargo run --features demo"), cx);
    assert_eq!(status(&runs, "demo", cx), Some(RunStatus::Failed));

    run(&runs, &config("app", "cargo run"), cx);
    assert!(matches!(
        status(&runs, "app", cx),
        Some(RunStatus::Running { .. })
    ));
    runs.update(cx, |runs, cx| {
        runs.stop(Path::new(TARKKA_ROOT), RunKind::Project, "app", cx)
    });
    cx.run_until_parked();
    assert_eq!(status(&runs, "app", cx), Some(RunStatus::Ended));
}

#[gpui::test]
fn a_local_configuration_runs_apart_from_the_projects_one_of_its_name(cx: &mut TestAppContext) {
    let runs = runs(cx);
    run(&runs, &config("app", "cargo run"), cx);
    let local = RunConfig {
        kind: RunKind::Local,
        ..config("app", "echo hi")
    };
    run(&runs, &local, cx);
    assert!(matches!(
        status(&runs, "app", cx),
        Some(RunStatus::Running { .. })
    ));
    let local = runs.read_with(cx, |runs, _| {
        runs.get(Path::new(TARKKA_ROOT), RunKind::Local, "app")
            .map(Run::status)
    });
    assert_eq!(local, Some(RunStatus::Ended));
}

#[gpui::test]
fn output_alone_changes_nothing_a_run_reports(cx: &mut TestAppContext) {
    let runs = runs(cx);
    run(&runs, &config("app", "cargo run"), cx);
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let _observing = cx.update(|cx| {
        let notified = notified.clone();
        cx.observe(&runs, move |_, _| notified.set(notified.get() + 1))
    });
    let terminal = terminal(&runs, "app", cx);
    terminal.update(cx, |terminal, cx| terminal.write(b"more output", cx));
    cx.run_until_parked();
    let screen = terminal.read_with(cx, |terminal, _| terminal.screen().contents());
    assert!(screen.contains("more output"), "{screen}");
    assert_eq!(notified.get(), 0);
}

#[gpui::test]
fn stopping_a_run_that_already_failed_keeps_its_failure(cx: &mut TestAppContext) {
    let runs = runs(cx);
    run(&runs, &config("demo", "cargo run --features demo"), cx);
    runs.update(cx, |runs, cx| {
        runs.stop(Path::new(TARKKA_ROOT), RunKind::Project, "demo", cx)
    });
    // Scrolling its log has its status read again.
    let terminal = terminal(&runs, "demo", cx);
    terminal.update(cx, |terminal, cx| terminal.scroll(1, cx));
    cx.run_until_parked();
    assert_eq!(status(&runs, "demo", cx), Some(RunStatus::Failed));
}

#[gpui::test]
fn running_again_starts_over_in_the_same_log(cx: &mut TestAppContext) {
    let runs = runs(cx);
    let app = config("app", "cargo run");
    run(&runs, &app, cx);
    let first = terminal(&runs, "app", cx);
    first.update(cx, |terminal, cx| terminal.write(b"typed", cx));
    cx.run_until_parked();

    run(&runs, &app, cx);
    assert_eq!(terminal(&runs, "app", cx), first);
    let screen = first.read_with(cx, |terminal, _| terminal.screen().contents());
    assert!(!screen.contains("typed"), "{screen}");
    assert!(matches!(
        status(&runs, "app", cx),
        Some(RunStatus::Running { .. })
    ));

    run(&runs, &config("app", "cargo run -p tarkka"), cx);
    assert_ne!(
        terminal(&runs, "app", cx),
        first,
        "a new command gets a new log"
    );
    let ended = first.read_with(cx, |terminal, _| terminal.status().clone());
    assert!(matches!(ended, TerminalStatus::Exited(_)), "{ended:?}");
}
