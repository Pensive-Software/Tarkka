//! What a view asks of a repository that isn't trusted yet, for the window to do once it is.

use std::{cell::Cell, rc::Rc};

use gpui::{App, Context, WeakEntity, Window};

type Act = dyn FnOnce(&mut Window, &mut App);

/// A control would change the repository, which isn't trusted. The window asks for trust, then
/// does what the control would have.
#[derive(Clone)]
pub(crate) struct TrustWanted(Rc<Cell<Option<Box<Act>>>>);

impl TrustWanted {
    pub(super) fn to<T: 'static>(
        view: WeakEntity<T>,
        act: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let act: Box<Act> = Box::new(move |window, cx| {
            view.update(cx, |view, cx| act(view, window, cx)).ok();
        });
        Self(Rc::new(Cell::new(Some(act))))
    }

    /// Acts only once, and not at all when the view that asked is gone.
    pub(crate) fn act(&self, window: &mut Window, cx: &mut App) {
        if let Some(act) = self.0.take() {
            act(window, cx)
        }
    }
}
