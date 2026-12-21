use std::sync::Arc;

use gpui::{AppContext, Entity, TestAppContext};

use super::*;
use crate::{
    Origin,
    fixtures::{FakePty, TARKKA_ROOT},
};

const SIZE: GridSize = GridSize { rows: 10, cols: 40 };

fn terminal(folder: &str, cx: &mut TestAppContext) -> Entity<Terminal> {
    let backend: Arc<dyn PtyBackend> = Arc::new(FakePty::default());
    let backend = Backend::new(backend, Origin::Terminal);
    cx.new(|cx| Terminal::new(backend, folder.into(), SIZE, cx))
}

fn typed(terminal: &Entity<Terminal>, text: &str, cx: &mut TestAppContext) {
    terminal.update(cx, |terminal, cx| terminal.write(text.as_bytes(), cx));
    cx.run_until_parked();
}

fn lines(terminal: &Entity<Terminal>, cx: &mut TestAppContext) -> Vec<String> {
    terminal.read_with(cx, |terminal, _| {
        let rows = terminal
            .screen()
            .rows(0, SIZE.cols)
            .map(|row| row.trim_end().to_owned());
        let mut rows: Vec<_> = rows.collect();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        rows
    })
}

#[gpui::test]
fn the_screen_shows_what_the_shell_prints(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    cx.run_until_parked();
    typed(&terminal, "echo hello\r", cx);
    assert_eq!(lines(&terminal, cx), ["❯ echo hello", "hello", "❯"]);
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Running);
        assert_eq!(terminal.title().as_deref(), Some("zsh"));
    });
}

#[gpui::test]
fn what_is_typed_while_the_shell_starts_reaches_it(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Starting);
    });
    typed(&terminal, "echo early\r", cx);
    assert!(lines(&terminal, cx).contains(&"early".to_owned()));
}

#[gpui::test]
fn typing_shows_the_newest_output_again(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    cx.run_until_parked();
    typed(&terminal, "cargo test\r", cx);
    let newest = lines(&terminal, cx);
    terminal.update(cx, |terminal, cx| terminal.scroll(3, cx));
    let scrolled = lines(&terminal, cx);
    assert_ne!(scrolled, newest);
    assert_eq!(scrolled[3..6], newest[..3]);
    typed(&terminal, "e", cx);
    assert_eq!(lines(&terminal, cx).last().unwrap(), "❯ e");
}

#[gpui::test]
fn an_exited_shell_restarts_on_an_empty_screen(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    cx.run_until_parked();
    typed(&terminal, "echo before\rexit\r", cx);
    terminal.read_with(cx, |terminal, _| {
        let exited = Exit {
            code: 0,
            signal: None,
        };
        assert_eq!(terminal.status(), &TerminalStatus::Exited(exited));
    });
    terminal.update(cx, |terminal, cx| terminal.restart(cx));
    cx.run_until_parked();
    assert_eq!(lines(&terminal, cx), ["❯"]);
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Running);
    });
}

#[gpui::test]
fn a_shell_that_fails_to_start_says_so(cx: &mut TestAppContext) {
    let terminal = terminal("~/no-such-worktree", cx);
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Failed);
        assert_eq!(terminal.title(), None);
    });
}

#[gpui::test]
fn an_ended_shell_exits_without_success(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    cx.run_until_parked();
    terminal.update(cx, |terminal, cx| terminal.end(cx));
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Exited(Exit::killed()));
    });
}

#[gpui::test]
fn a_shell_ended_while_it_starts_never_runs(cx: &mut TestAppContext) {
    let terminal = terminal(TARKKA_ROOT, cx);
    terminal.update(cx, |terminal, cx| terminal.end(cx));
    cx.run_until_parked();
    terminal.read_with(cx, |terminal, _| {
        assert_eq!(terminal.status(), &TerminalStatus::Exited(Exit::killed()));
        assert!(terminal.process.is_none());
    });
}
