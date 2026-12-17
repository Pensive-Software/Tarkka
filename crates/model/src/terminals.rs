//! The terminals open in each worktree. Each keeps running while something else is shown, until
//! it's ended or Tarkka quits.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, AppContext, Context, Entity, EntityId, Global, Task};

use crate::{Backend, GridSize, Origin, PtyBackend, Terminal, UNDO_FOR};

#[derive(Default)]
pub struct Terminals {
    /// None where no shell can run, such as in a browser.
    backend: Option<Backend<dyn PtyBackend>>,
    /// Each worktree's terminals by its folder, the one used last first.
    open: HashMap<PathBuf, Vec<Entity<Terminal>>>,
    /// Terminals whose tab closed, which end once [`UNDO_FOR`] passes unless reopened.
    closing: HashMap<EntityId, (Entity<Terminal>, Task<()>)>,
}

struct GlobalTerminals(Entity<Terminals>);

impl Global for GlobalTerminals {}

impl Terminals {
    pub fn new(backend: Option<Arc<dyn PtyBackend>>) -> Self {
        Self {
            backend: backend.map(|backend| Backend::new(backend, Origin::Terminal)),
            ..Self::default()
        }
    }

    /// The app's terminals, made with none available on first use.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(terminals) = Self::try_global(cx) {
            return terminals;
        }
        let terminals = cx.new(|_| Self::default());
        Self::set_global(terminals.clone(), cx);
        terminals
    }

    /// The app's terminals, unless none were made yet.
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        Some(cx.try_global::<GlobalTerminals>()?.0.clone())
    }

    pub fn set_global(terminals: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalTerminals(terminals));
    }

    /// Whether a shell can run here, so a view knows to offer one.
    pub fn available(&self) -> bool {
        self.backend.is_some()
    }

    /// The terminals open in the worktree at `folder`, the one used last first.
    pub fn in_worktree(&self, folder: &Path) -> &[Entity<Terminal>] {
        self.open.get(folder).map_or(&[], Vec::as_slice)
    }

    /// Starts a shell in the worktree at `folder`, unless none is available.
    pub fn open(
        &mut self,
        folder: &Path,
        size: GridSize,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Terminal>> {
        let backend = self.backend.clone()?;
        let folder = folder.to_path_buf();
        let terminal = cx.new(|cx| Terminal::new(backend, folder.clone(), size, cx));
        self.open
            .entry(folder)
            .or_default()
            .insert(0, terminal.clone());
        cx.notify();
        Some(terminal)
    }

    /// Puts `terminal` first in its worktree's list, as the one used last.
    pub fn used(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        let folder = terminal.read(cx).folder();
        let Some(list) = self.open.get_mut(folder) else {
            return;
        };
        if let Some(at) = list.iter().position(|open| open == terminal) {
            let terminal = list.remove(at);
            list.insert(0, terminal);
            cx.notify();
        }
    }

    /// Takes `terminal` off its worktree's list and ends it once [`UNDO_FOR`] passes, for a tab
    /// that closed and can come back.
    pub fn close(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        if !self.take(terminal, cx) {
            return;
        }
        let id = terminal.entity_id();
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            this.update(cx, |terminals, cx| {
                if let Some((terminal, _)) = terminals.closing.remove(&id) {
                    terminal.update(cx, |terminal, cx| terminal.end(cx));
                }
            })
            .ok();
        });
        self.closing.insert(id, (terminal.clone(), expiry));
    }

    /// Lists a terminal [`Self::close`] took off again, first, before it ends.
    pub fn reopen(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        if self.closing.remove(&terminal.entity_id()).is_none() {
            return;
        }
        let folder = terminal.read(cx).folder().to_path_buf();
        self.open
            .entry(folder)
            .or_default()
            .insert(0, terminal.clone());
        cx.notify();
    }

    /// Ends `terminal` now, such as one ended from the list rather than from its tab.
    pub fn end(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        self.take(terminal, cx);
        self.closing.remove(&terminal.entity_id());
        terminal.update(cx, |terminal, cx| terminal.end(cx));
    }

    /// Takes `terminal` off its worktree's list, returning whether it was there.
    fn take(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) -> bool {
        let folder = terminal.read(cx).folder().to_path_buf();
        let Some(list) = self.open.get_mut(&folder) else {
            return false;
        };
        let before = list.len();
        list.retain(|open| open != terminal);
        let taken = list.len() < before;
        if list.is_empty() {
            self.open.remove(&folder);
        }
        if taken {
            cx.notify();
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::{
        TerminalStatus,
        fixtures::{FakePty, HARBOR_ROOT, TARKKA_ROOT},
    };

    const SIZE: GridSize = GridSize { rows: 10, cols: 40 };

    fn terminals(cx: &mut TestAppContext) -> Entity<Terminals> {
        cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))))
    }

    fn open(
        terminals: &Entity<Terminals>,
        folder: &str,
        cx: &mut TestAppContext,
    ) -> Entity<Terminal> {
        let folder = Path::new(folder);
        let terminal = terminals.update(cx, |terminals, cx| terminals.open(folder, SIZE, cx));
        cx.run_until_parked();
        terminal.unwrap()
    }

    fn listed(
        terminals: &Entity<Terminals>,
        folder: &str,
        cx: &mut TestAppContext,
    ) -> Vec<EntityId> {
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
    fn an_ended_terminal_leaves_the_list_at_once(cx: &mut TestAppContext) {
        let terminals = terminals(cx);
        let terminal = open(&terminals, TARKKA_ROOT, cx);
        terminals.update(cx, |terminals, cx| terminals.end(&terminal, cx));
        cx.run_until_parked();
        assert!(listed(&terminals, TARKKA_ROOT, cx).is_empty());
        assert!(!running(&terminal, cx));
    }
}
