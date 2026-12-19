//! The terminals open in each worktree. Each keeps running while something else is shown, until
//! it's ended or Tarkka quits.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{App, AppContext, Context, Entity, Global, Task};

use crate::{Backend, GridSize, Origin, PtyBackend, Terminal, UNDO_FOR, clock};

#[derive(Default)]
pub struct Terminals {
    /// None where no shell can run, such as in a browser.
    backend: Option<Backend<dyn PtyBackend>>,
    /// Each worktree's terminals by its folder, the one used last first.
    open: HashMap<PathBuf, Vec<Entity<Terminal>>>,
    /// Terminals whose tab closed, which end once [`UNDO_FOR`] passes unless reopened, in the
    /// order they closed.
    closing: Vec<Closing>,
    /// The time a closing terminal's time is measured from, fixed in mocks so they don't change.
    /// The clock otherwise.
    pub as_of: Option<SystemTime>,
}

/// A terminal whose tab closed, and how much of its time to come back is left.
pub struct Closing {
    terminal: Entity<Terminal>,
    left: Duration,
    /// While its time runs: since when, and the task that ends it once `left` runs out.
    running: Option<(SystemTime, Task<()>)>,
}

impl Closing {
    pub fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    /// Whether its time is held, as while the pointer is on its Undo.
    pub fn held(&self) -> bool {
        self.running.is_none()
    }

    pub fn left_at(&self, now: SystemTime) -> Duration {
        match &self.running {
            Some((since, _)) => self
                .left
                .saturating_sub(now.duration_since(*since).unwrap_or_default()),
            None => self.left,
        }
    }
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

    pub fn now(&self) -> SystemTime {
        self.as_of.unwrap_or_else(clock::now)
    }

    /// The terminals closing in the worktree at `folder`, in the order they closed.
    pub fn closing_in<'a>(
        &'a self,
        folder: &'a Path,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Closing> {
        (self.closing.iter()).filter(move |closing| closing.terminal.read(cx).folder() == folder)
    }

    /// Takes `terminal` off its worktree's list and ends it once [`UNDO_FOR`] passes, for a tab
    /// that closed and can come back.
    pub fn close(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        if !self.take(terminal, cx) {
            return;
        }
        self.closing.push(Closing {
            terminal: terminal.clone(),
            left: UNDO_FOR,
            running: None,
        });
        self.run_out(terminal, cx);
    }

    /// Keeps closing `terminal` from ending while `held`, as while the pointer is on its Undo,
    /// and lets the rest of its time run once it's let go.
    pub fn hold_closing(
        &mut self,
        terminal: &Entity<Terminal>,
        held: bool,
        cx: &mut Context<Self>,
    ) {
        let now = self.now();
        let Some(closing) = self
            .closing
            .iter_mut()
            .find(|closing| &closing.terminal == terminal)
        else {
            return;
        };
        // Running means not held, so a repeated hover event changes nothing.
        match (held, closing.held()) {
            (true, false) => {
                closing.left = closing.left_at(now);
                closing.running = None;
                cx.notify();
            }
            (false, true) => self.run_out(terminal, cx),
            _ => {}
        }
    }

    /// Ends closing `terminal` once the rest of its time passes.
    fn run_out(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        let now = self.now();
        let Some(closing) = self
            .closing
            .iter_mut()
            .find(|closing| &closing.terminal == terminal)
        else {
            return;
        };
        let left = closing.left;
        let terminal = terminal.clone();
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            this.update(cx, |terminals, cx| terminals.end(&terminal, cx))
                .ok();
        });
        closing.running = Some((now, end));
        cx.notify();
    }

    /// Lists a terminal [`Self::close`] took off again, first, before it ends.
    pub fn reopen(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        if !self.stop_closing(terminal, cx) {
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
        self.stop_closing(terminal, cx);
        terminal.update(cx, |terminal, cx| terminal.end(cx));
    }

    /// Takes `terminal` off the closing list, returning whether it was there.
    fn stop_closing(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) -> bool {
        let before = self.closing.len();
        self.closing.retain(|closing| &closing.terminal != terminal);
        let stopped = self.closing.len() < before;
        if stopped {
            cx.notify();
        }
        stopped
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
mod tests;
