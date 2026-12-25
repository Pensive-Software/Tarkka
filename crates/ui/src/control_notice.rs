//! Notices that show on the control they're about rather than as a toast.

use std::time::Duration;

use components::{Tone, Tooltip};
use gpui::{Context, Task};
use model::{Notice, Severity};

use crate::notices;

pub(crate) const NOTICE_FOR: Duration = Duration::from_secs(3);

/// The notices on a view's controls `C`, each until its own timer clears it. Any number of
/// controls can show one, and one tooltip at a time says what a failure or a hint was.
pub(crate) struct ControlNotice<C> {
    /// Oldest first.
    shown: Vec<Shown<C>>,
    /// The control under the pointer, whose tooltip shows in place of the newest one's.
    hovered: Option<C>,
}

struct Shown<C> {
    control: C,
    notice: Notice,
    _clear: Task<()>,
}

impl<C> Default for ControlNotice<C> {
    fn default() -> Self {
        Self {
            shown: Vec::new(),
            hovered: None,
        }
    }
}

impl<C: Copy + PartialEq + 'static> ControlNotice<C> {
    /// Replaces any notice `control` showed. `slots` finds these notices on the view once the time
    /// is up.
    pub(crate) fn show<V: 'static>(
        &mut self,
        control: C,
        notice: Notice,
        slots: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        let clear = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(NOTICE_FOR).await;
            view.update(cx, |view, cx| {
                slots(view).clear(control);
                cx.notify();
            })
            .ok();
        });
        self.hold(control, notice, clear);
    }

    fn hold(&mut self, control: C, notice: Notice, clear: Task<()>) {
        self.clear(control);
        self.shown.push(Shown {
            control,
            notice,
            _clear: clear,
        });
    }

    pub(crate) fn clear(&mut self, control: C) {
        self.shown.retain(|shown| shown.control != control);
    }

    pub(crate) fn hover(&mut self, control: C, hovered: bool) {
        if hovered {
            self.hovered = Some(control);
        } else if self.hovered == Some(control) {
            self.hovered = None;
        }
    }

    pub(crate) fn on(&self, control: C) -> Option<&Notice> {
        self.newest(|shown| shown == control)
            .map(|(_, notice)| notice)
    }

    pub(crate) fn newest(&self, matching: impl Fn(C) -> bool) -> Option<(C, &Notice)> {
        self.shown
            .iter()
            .rev()
            .find(|shown| matching(shown.control))
            .map(|shown| (shown.control, &shown.notice))
    }

    pub(crate) fn shown(&self) -> Option<(C, &Notice)> {
        self.newest(|_| true)
    }

    /// Neutral with no notice on it.
    pub(crate) fn tone(&self, control: C) -> Tone {
        self.on(control)
            .map_or(Tone::Neutral, |notice| notices::tone(notice.severity))
    }

    /// Only one tooltip shows at a time: the hovered control's, if it has a failure or a hint, or
    /// else the newest one's.
    pub(crate) fn says_why(&self, control: C) -> bool {
        let says_why = |control| self.on(control).is_some_and(has_reason);
        let newest = || {
            let shown = self.shown.iter().rev();
            shown
                .map(|shown| shown.control)
                .find(|&shown| says_why(shown))
        };
        let showing = self
            .hovered
            .filter(|&hovered| says_why(hovered))
            .or_else(newest);
        showing == Some(control)
    }

    /// A success has no tooltip, since it shows on the control alone.
    pub(crate) fn tooltip(&self, control: C) -> Option<Tooltip> {
        self.says_why(control)
            .then(|| self.on(control).map(notices::tooltip))
            .flatten()
    }
}

fn has_reason(notice: &Notice) -> bool {
    notice.severity != Severity::Success
}

#[cfg(feature = "mocks")]
mod mocks;

#[cfg(test)]
mod tests;
