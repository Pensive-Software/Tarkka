//! The terminals open in each worktree. Each keeps running while something else is shown, until
//! it's ended, its worktree is deleted or Tarkka quits.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use gpui::{App, AppContext, Context, Entity, Global, Task};

use crate::{Backend, Countdown, Failure, GridSize, Origin, PtyBackend, Terminal, UNDO_FOR};

#[derive(Default)]
pub struct Terminals {
    /// None where no shell can run, such as in a browser.
    backend: Option<Backend<dyn PtyBackend>>,
    /// Each worktree's terminals by its folder, the one used last first.
    open: HashMap<PathBuf, Vec<Entity<Terminal>>>,
    /// Terminals whose tab closed, which end once [`UNDO_FOR`] passes unless reopened, in the
    /// order they closed.
    closing: Vec<Closing>,
}

/// A terminal whose tab closed, and how much of its time to come back is left.
pub struct Closing {
    terminal: Entity<Terminal>,
    /// Held while the pointer is on its Undo.
    countdown: Countdown,
}

impl Closing {
    pub fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    pub fn countdown(&self) -> &Countdown {
        &self.countdown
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
            countdown: Countdown::new(UNDO_FOR),
        });
        self.run_out(terminal, cx);
    }

    /// Takes `ago` off the time each closing terminal has left, as if it closed that long ago,
    /// for a mock, whose clock holds still.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn closed_ago(&mut self, ago: std::time::Duration, cx: &mut Context<Self>) {
        let closing: Vec<Entity<Terminal>> = (self.closing.iter_mut())
            .map(|closing| {
                closing.countdown = Countdown::new(UNDO_FOR.saturating_sub(ago));
                closing.terminal.clone()
            })
            .collect();
        for terminal in closing {
            self.run_out(&terminal, cx);
        }
    }

    /// Keeps closing `terminal` from ending while `held`, as while the pointer is on its Undo,
    /// and lets the rest of its time run once it's let go.
    pub fn hold_closing(
        &mut self,
        terminal: &Entity<Terminal>,
        held: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(closing) = self.closing_mut(terminal) else {
            return;
        };
        // Running means not held, so a repeated hover event changes nothing.
        match (held, closing.countdown.held()) {
            (true, false) => {
                closing.countdown.hold(cx);
                cx.notify();
            }
            (false, true) => self.run_out(terminal, cx),
            _ => {}
        }
    }

    /// Ends closing `terminal` once the rest of its time passes.
    fn run_out(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        let Some(closing) = self.closing_mut(terminal) else {
            return;
        };
        let terminal = terminal.clone();
        (closing.countdown).run(cx, move |terminals, cx| terminals.end(&terminal, cx));
        cx.notify();
    }

    fn closing_mut(&mut self, terminal: &Entity<Terminal>) -> Option<&mut Closing> {
        (self.closing.iter_mut()).find(|closing| &closing.terminal == terminal)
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

    /// Ends every terminal in the worktree at `folder` now, those closing too.
    pub(crate) fn end_in(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let closing = self.closing_in(folder, cx).map(Closing::terminal);
        let ending: Vec<_> = closing.chain(self.in_worktree(folder)).cloned().collect();
        for terminal in ending {
            self.end(&terminal, cx);
        }
    }

    /// The folders with a terminal, those with only closing ones too.
    pub(crate) fn folders(&self, cx: &App) -> HashSet<PathBuf> {
        let closing = self.closing.iter().map(|it| it.terminal.read(cx).folder());
        let open = self.open.keys().map(PathBuf::as_path);
        open.chain(closing).map(Path::to_path_buf).collect()
    }

    /// Which of `folders` a deleted worktree left behind, asked off the UI thread.
    pub(crate) fn left_behind(
        &self,
        folders: HashSet<PathBuf>,
        cx: &mut App,
    ) -> Task<Result<Vec<PathBuf>>> {
        let Some(backend) = &self.backend else {
            return Task::ready(Ok(Vec::new()));
        };
        backend.call(
            Failure::quiet("Couldn't look for deleted worktrees"),
            move |backend| {
                let folders = folders.into_iter();
                Ok(folders.filter(|it| backend.left_behind(it)).collect())
            },
            cx,
        )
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
