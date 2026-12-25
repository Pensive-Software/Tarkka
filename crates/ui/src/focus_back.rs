//! What had the keyboard focus when something opened over it, to give the focus back to when that
//! closes.

use gpui::{App, FocusHandle, WeakFocusHandle, Window};

pub(crate) struct FocusBack(Option<WeakFocusHandle>);

impl FocusBack {
    pub fn remember(window: &Window, cx: &App) -> Self {
        Self(window.focused(cx).map(|focus| focus.downgrade()))
    }

    /// False when what had the focus is gone, for the caller to focus something else. If the next
    /// frame doesn't draw it, the window's catch for focus lost to nothing gives the focus to what
    /// the window shows.
    pub fn give_back(self, window: &mut Window, cx: &mut App) -> bool {
        let Some(back) = self.0.and_then(|back| back.upgrade()) else {
            return false;
        };
        window.focus(&back, cx);
        true
    }

    /// For something that covered the view rather than took its place on screen. False when what
    /// had the focus is gone or isn't drawn inside `within`.
    pub fn give_back_within(self, within: &FocusHandle, window: &mut Window, cx: &mut App) -> bool {
        let back = self.0.and_then(|back| back.upgrade());
        let Some(back) = back.filter(|back| within.contains(back, window)) else {
            return false;
        };
        window.focus(&back, cx);
        true
    }
}
