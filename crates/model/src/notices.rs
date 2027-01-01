//! The app's notices: warnings and errors held until dismissed, and those waiting to show as toasts,
//! which are errors, successes, work under way and the warnings that [`Notices::toast`] posts.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    time::SystemTime,
};

use gpui::{App, AppContext, Context, Entity, Global};

use crate::{Notice, Severity, clock};

/// A warning or error the user hasn't dismissed. A repeat counts here instead of adding a row.
#[derive(Clone, Debug)]
pub struct Held {
    pub id: u64,
    pub notice: Notice,
    pub count: usize,
    /// When it last happened.
    pub at: SystemTime,
}

#[derive(Default)]
pub struct Notices {
    next_id: u64,
    held: Vec<Held>,
    toasts: Vec<(u64, Notice)>,
    /// Toasts under the pointer, by id, with how many windows hold each.
    paused: HashMap<u64, usize>,
    errors_reported: usize,
    /// Paused toasts whose time ran out in some window.
    due: HashSet<u64>,
    /// The time ages are measured from, fixed in fixtures so mocks don't change. The clock
    /// otherwise.
    pub as_of: Option<SystemTime>,
}

struct GlobalNotices(Entity<Notices>);

impl Global for GlobalNotices {}

impl Notices {
    /// The app's notices, made on first use.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(notices) = cx.try_global::<GlobalNotices>() {
            return notices.0.clone();
        }
        let notices = cx.new(|_| Self::default());
        Self::set_global(notices.clone(), cx);
        notices
    }

    /// Makes `notices` the app's, such as a fresh store for a mock so its samples stay out of the
    /// app's own.
    pub fn set_global(notices: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalNotices(notices));
    }

    pub fn post(notice: Notice, cx: &mut App) {
        Self::global(cx).update(cx, |notices, cx| notices.report(notice, cx));
    }

    /// Toasts `notice` whatever its severity, for what the person waits to hear of.
    pub fn toast(notice: Notice, cx: &mut App) {
        Self::global(cx).update(cx, |notices, cx| notices.add(notice, true, cx));
    }

    /// Successes toast and fade. Warnings only go to the held list, so a noisy source can't take
    /// over the screen. Errors do both.
    pub fn report(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let toast = notice.severity != Severity::Warning;
        self.add(notice, toast, cx);
    }

    /// Holds `notice` without a toast, for one already showing on the control it's about.
    pub fn report_shown(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.add(notice, false, cx);
    }

    /// [`Self::report_shown`], dropping the held notice with the same origin and title first, so
    /// a failure that repeats holds only its latest.
    pub fn replace_shown(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let same =
            |held: &Held| held.notice.origin == notice.origin && held.notice.title == notice.title;
        self.held.retain(|held| !same(held));
        self.add(notice, false, cx);
    }

    /// Toasts that work is under way, until [`Self::turn`] or [`Self::fold`] gets the id this returns.
    pub fn start(&mut self, notice: Notice, cx: &mut Context<Self>) -> u64 {
        self.add(notice, true, cx)
    }

    /// Reports `notice` in place of the toast `started`.
    pub fn turn(&mut self, started: u64, notice: Notice, cx: &mut Context<Self>) {
        self.add(notice.clone(), false, cx);
        let mut toasts = self.toasts.iter_mut();
        if let Some((_, toast)) = toasts.find(|(id, _)| *id == started) {
            *toast = notice;
        }
    }

    pub(crate) fn add(&mut self, notice: Notice, toast: bool, cx: &mut Context<Self>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let at = self.now();
        if notice.severity == Severity::Error {
            self.errors_reported += 1;
        }
        if notice.severity > Severity::Success {
            match self.held.iter_mut().find(|held| held.notice == notice) {
                Some(held) => {
                    held.count += 1;
                    held.at = at;
                }
                None => self.held.push(Held {
                    id,
                    notice: notice.clone(),
                    count: 1,
                    at,
                }),
            }
        }
        if toast {
            self.toasts.push((id, notice));
        }
        cx.notify();
        id
    }

    pub fn now(&self) -> SystemTime {
        self.as_of.unwrap_or_else(clock::now)
    }

    /// Every error ever reported, repeats included, so a view can tell a new one arrived.
    pub fn errors_reported(&self) -> usize {
        self.errors_reported
    }

    /// Errors first, then warnings, newest first within each.
    pub fn held(&self) -> Vec<&Held> {
        let mut held: Vec<&Held> = self.held.iter().collect();
        held.sort_by_key(|held| Reverse((held.notice.severity, held.at)));
        held
    }

    /// How many errors and how many warnings are held.
    pub fn counts(&self) -> (usize, usize) {
        let errors = self
            .held
            .iter()
            .filter(|held| held.notice.severity == Severity::Error)
            .count();
        (errors, self.held.len() - errors)
    }

    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.held.retain(|held| held.id != id);
        cx.notify();
    }

    /// Stops holding `notice`, whose cause is gone.
    pub fn withdraw(&mut self, notice: &Notice, cx: &mut Context<Self>) {
        self.held.retain(|held| held.notice != *notice);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.held.clear();
        cx.notify();
    }

    /// The notices still waiting to toast, oldest first, by id.
    pub fn toasts(&self) -> &[(u64, Notice)] {
        &self.toasts
    }

    /// Done toasting: an error or a warning stays held, a success is gone.
    pub fn fold(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|(toast, _)| *toast != id);
        self.paused.remove(&id);
        self.due.remove(&id);
        cx.notify();
    }

    /// A window's time for the toast ran out. It folds unless another window has it under the
    /// pointer, in which case that window's own time decides.
    pub fn expire(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.paused.contains_key(&id) {
            self.due.insert(id);
        } else {
            self.fold(id, cx);
        }
    }

    /// Keeps the toast from expiring while a window has it under the pointer.
    pub fn pause(&mut self, id: u64) {
        *self.paused.entry(id).or_default() += 1;
    }

    /// The pointer left the toast in one window, which then lets the rest of its time run.
    pub fn resume(&mut self, id: u64) {
        if let Some(count) = self.paused.get_mut(&id) {
            *count -= 1;
            if *count == 0 {
                self.paused.remove(&id);
            }
        }
    }

    /// A window that held the toast closed, so it has no time left to run. The toast folds now if
    /// another window's time already ran out.
    pub fn let_go(&mut self, id: u64, cx: &mut Context<Self>) {
        self.resume(id);
        if !self.paused.contains_key(&id) && self.due.contains(&id) {
            self.fold(id, cx);
        }
    }
}

#[cfg(test)]
mod tests;
