//! The toast for work that no control on screen shows: that it's under way, once it's slow, and then
//! how it went, in its place.

use std::{cell::Cell, rc::Rc};

use gpui::App;

use crate::{Notice, Notices};

/// Shared by the work and by the report of its failure, so only one of them says how it went.
#[derive(Clone, Default)]
pub(crate) struct Progress(Rc<State>);

#[derive(Default)]
struct State {
    toast: Cell<Option<u64>>,
    ended: Cell<bool>,
}

impl Progress {
    /// Toasts `notice` until the work ends, unless it has.
    pub fn start(&self, notice: Notice, cx: &mut App) {
        if !self.0.ended.get() {
            let started = Notices::global(cx).update(cx, |it, cx| it.start(notice, cx));
            self.0.toast.set(Some(started));
        }
    }

    pub fn toasts(&self) -> bool {
        self.0.toast.get().is_some()
    }

    /// Takes the toast away, for a control that shows the work now. How it went can still toast.
    pub fn hide(&self, cx: &mut App) {
        if let Some(started) = self.0.toast.take() {
            Notices::global(cx).update(cx, |it, cx| it.fold(started, cx));
        }
    }

    /// Says how it went with `notice`, or with `None` leaves that to what else shows it. Only the
    /// first call counts.
    pub fn end(&self, notice: Option<Notice>, cx: &mut App) {
        if self.0.ended.replace(true) {
            return;
        }
        let started = self.0.toast.take();
        let notices = Notices::global(cx);
        match (started, notice) {
            (Some(started), Some(notice)) => {
                notices.update(cx, |it, cx| it.turn(started, notice, cx))
            }
            (Some(started), None) => notices.update(cx, |it, cx| it.fold(started, cx)),
            (None, Some(notice)) => Notices::toast(notice, cx),
            (None, None) => {}
        }
    }
}
