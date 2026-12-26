use std::{sync::Arc, time::Duration};

use gpui::TestAppContext;
use model::{
    RunConfig,
    fixtures::{FakePty, TARKKA_ROOT},
};

use super::*;

#[test]
fn a_stopped_run_says_so_with_or_without_a_signal() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let ended = Some(now - Duration::from_secs(120));
    let exited = |code, signal: Option<&str>| {
        TerminalStatus::Exited(Exit {
            code,
            signal: signal.map(Into::into),
        })
    };
    let stopped = |exit| going(RunStatus::Ended, &exit, ended, now);
    assert_eq!(stopped(exited(1, None)), "Stopped · 2m ago");
    assert_eq!(stopped(exited(1, Some("Killed"))), "Stopped · 2m ago");
    assert_eq!(stopped(exited(0, None)), "Exited with 0 · 2m ago");
    let failed = |exit| going(RunStatus::Failed, &exit, ended, now);
    assert_eq!(
        failed(exited(1, Some("Segmentation fault"))),
        "Segmentation fault · 2m ago"
    );
    assert_eq!(failed(exited(101, None)), "Exited with 101 · 2m ago");
}

#[gpui::test]
fn a_log_follows_its_configuration_into_the_terminal_a_new_command_prints_in(
    cx: &mut TestAppContext,
) {
    let runs = cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))));
    cx.update(|cx| Runs::set_global(runs.clone(), cx));
    let folder = Path::new(TARKKA_ROOT);
    let run = |command: &str, cx: &mut TestAppContext| {
        let config = RunConfig {
            name: "app".into(),
            command: command.into(),
            kind: RunKind::Project,
            script: None,
        };
        runs.update(cx, |runs, cx| runs.run(folder, &config, None, cx));
        cx.run_until_parked();
        runs.read_with(cx, |runs, _| {
            runs.get(folder, RunKind::Project, "app")
                .unwrap()
                .terminal()
                .clone()
        })
    };
    let first = run("echo one", cx);
    let log = cx.new(|cx| {
        RunLogView::new(
            folder.into(),
            RunKind::Project,
            "app".into(),
            first.clone(),
            cx,
        )
    });

    let second = run("echo two", cx);
    assert_ne!(second, first);
    log.read_with(cx, |log, _| assert_eq!(log.terminal, second));
}
