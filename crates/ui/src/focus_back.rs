//! What had the keyboard focus when something opened over it, such as a menu, the palette,
//! Settings or a dialog, to give the focus back to when that closes.

use gpui::{App, FocusHandle, WeakFocusHandle, Window};

pub(crate) struct FocusBack(Option<WeakFocusHandle>);

impl FocusBack {
    /// Remembers what has the focus now.
    pub fn remember(window: &Window, cx: &App) -> Self {
        Self(window.focused(cx).map(|focus| focus.downgrade()))
    }

    /// Focuses what had the focus, while it's still there. False when it's gone, for the caller
    /// to focus something else. If the next frame doesn't draw it, the window's catch for focus
    /// lost to nothing gives the focus to what the window shows.
    pub fn give_back(self, window: &mut Window, cx: &mut App) -> bool {
        let Some(back) = self.0.and_then(|back| back.upgrade()) else {
            return false;
        };
        window.focus(&back, cx);
        true
    }

    /// Focuses what had the focus, while it's still there and drawn inside `within`, for what
    /// covered it rather than took its place on screen. False when it isn't.
    pub fn give_back_within(self, within: &FocusHandle, window: &mut Window, cx: &mut App) -> bool {
        let back = self.0.and_then(|back| back.upgrade());
        let Some(back) = back.filter(|back| within.contains(back, window)) else {
            return false;
        };
        window.focus(&back, cx);
        true
    }
}
