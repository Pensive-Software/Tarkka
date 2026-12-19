use gpui::{EntityId, TestAppContext};

use super::*;
use crate::{
    TerminalStatus,
    fixtures::{FakePty, HARBOR_ROOT, TARKKA_ROOT},
};

const SIZE: GridSize = GridSize { rows: 10, cols: 40 };

fn terminals(cx: &mut TestAppContext) -> Entity<Terminals> {
    cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))))
}

fn open(terminals: &Entity<Terminals>, folder: &str, cx: &mut TestAppContext) -> Entity<Terminal> {
    let folder = Path::new(folder);
    let terminal = terminals.update(cx, |terminals, cx| terminals.open(folder, SIZE, cx));
    cx.run_until_parked();
    terminal.unwrap()
}

fn listed(terminals: &Entity<Terminals>, folder: &str, cx: &mut TestAppContext) -> Vec<EntityId> {
    terminals.read_with(cx, |terminals, _| {
        let open = terminals.in_worktree(Path::new(folder));
        open.iter().map(Entity::entity_id).collect()
    })
}

fn running(terminal: &Entity<Terminal>, cx: &mut TestAppContext) -> bool {
    terminal.read_with(cx, |terminal, _| {
        terminal.status() == &TerminalStatus::Running
    })
}

#[gpui::test]
fn without_a_backend_no_terminal_opens(cx: &mut TestAppContext) {
    let terminals = cx.new(|_| Terminals::new(None));
    terminals.update(cx, |terminals, cx| {
        assert!(!terminals.available());
        assert!(terminals.open(Path::new(TARKKA_ROOT), SIZE, cx).is_none());
    });
}

#[gpui::test]
fn each_worktree_lists_its_terminals_by_last_use(cx: &mut TestAppContext) {
    let terminals = terminals(cx);
    let first = open(&terminals, TARKKA_ROOT, cx);
    let second = open(&terminals, TARKKA_ROOT, cx);
    let elsewhere = open(&terminals, HARBOR_ROOT, cx);
    let ids = |terminals: &[&Entity<Terminal>]| -> Vec<EntityId> {
        terminals
            .iter()
            .map(|terminal| terminal.entity_id())
            .collect()
    };
    assert_eq!(listed(&terminals, TARKKA_ROOT, cx), ids(&[&second, &first]));
    assert_eq!(listed(&terminals, HARBOR_ROOT, cx), ids(&[&elsewhere]));
    terminals.update(cx, |terminals, cx| terminals.used(&first, cx));
    assert_eq!(listed(&terminals, TARKKA_ROOT, cx), ids(&[&first, &second]));
}

#[gpui::test]
fn a_closed_terminal_ends_once_the_undo_time_passes(cx: &mut TestAppContext) {
    let terminals = terminals(cx);
    let terminal = open(&terminals, TARKKA_ROOT, cx);
    terminals.update(cx, |terminals, cx| terminals.close(&terminal, cx));
    assert!(listed(&terminals, TARKKA_ROOT, cx).is_empty());
    cx.executor().advance_clock(UNDO_FOR / 2);
    cx.run_until_parked();
    assert!(running(&terminal, cx));
    cx.executor().advance_clock(UNDO_FOR);
    cx.run_until_parked();
    assert!(!running(&terminal, cx));
}

#[gpui::test]
fn a_reopened_terminal_keeps_running(cx: &mut TestAppContext) {
    let terminals = terminals(cx);
    let terminal = open(&terminals, TARKKA_ROOT, cx);
    terminals.update(cx, |terminals, cx| {
        terminals.close(&terminal, cx);
        terminals.reopen(&terminal, cx);
    });
    cx.executor().advance_clock(UNDO_FOR * 2);
    cx.run_until_parked();
    assert!(running(&terminal, cx));
    assert_eq!(listed(&terminals, TARKKA_ROOT, cx), [terminal.entity_id()]);
}

#[gpui::test]
fn a_held_terminal_keeps_the_time_it_had_left(cx: &mut TestAppContext) {
    let terminals = terminals(cx);
    let terminal = open(&terminals, TARKKA_ROOT, cx);
    let start = crate::fixtures::as_of();
    terminals.update(cx, |terminals, cx| {
        terminals.as_of = Some(start);
        terminals.close(&terminal, cx);
    });
    // Moves the clock the time left is read from with the one the shell ends by.
    let pass = |by: Duration, cx: &mut TestAppContext| {
        terminals.update(cx, |terminals, _| {
            terminals.as_of = Some(terminals.now() + by)
        });
        cx.executor().advance_clock(by);
        cx.run_until_parked();
    };
    let hold = |held: bool, cx: &mut TestAppContext| {
        terminals.update(cx, |terminals, cx| {
            terminals.hold_closing(&terminal, held, cx)
        });
    };
    pass(UNDO_FOR / 2, cx);
    hold(true, cx);
    pass(UNDO_FOR * 2, cx);
    assert!(running(&terminal, cx));

    hold(false, cx);
    pass(UNDO_FOR / 4, cx);
    assert!(running(&terminal, cx));
    pass(UNDO_FOR / 2, cx);
    assert!(!running(&terminal, cx));
    let closing = terminals.read_with(cx, |terminals, cx| {
        terminals.closing_in(Path::new(TARKKA_ROOT), cx).count()
    });
    assert_eq!(closing, 0);
}

#[gpui::test]
fn an_ended_terminal_leaves_the_list_at_once(cx: &mut TestAppContext) {
    let terminals = terminals(cx);
    let terminal = open(&terminals, TARKKA_ROOT, cx);
    terminals.update(cx, |terminals, cx| terminals.end(&terminal, cx));
    cx.run_until_parked();
    assert!(listed(&terminals, TARKKA_ROOT, cx).is_empty());
    assert!(!running(&terminal, cx));
}
