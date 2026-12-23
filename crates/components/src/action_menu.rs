//! A menu of actions under the control that opens it, where one that can't run right now is
//! grayed out with the reason under it.

use gpui::{App, ElementId, Window, prelude::*};

use crate::{
    Callback, Opened, callback,
    menu::{MenuAction, action_rows, menu},
};

/// The menu, which opens under its parent's left edge. The parent must be `relative`.
#[derive(IntoElement)]
pub struct ActionMenu {
    id: ElementId,
    actions: Vec<MenuAction>,
    opened: Opened,
    on_pick: Option<Callback<usize>>,
    on_close: Option<Callback<()>>,
}

impl ActionMenu {
    pub fn new(id: impl Into<ElementId>, actions: impl IntoIterator<Item = MenuAction>) -> Self {
        Self {
            id: id.into(),
            actions: actions.into_iter().collect(),
            opened: Opened::default(),
            on_pick: None,
            on_close: None,
        }
    }

    /// The focus it holds while open, and the row filled as if the pointer were on it.
    pub fn opened(mut self, opened: Opened) -> Self {
        self.opened = opened;
        self
    }

    /// Called with the index of the action clicked, before `on_close`.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(std::rc::Rc::new(handler));
        self
    }

    /// Called on a click outside the menu, and after a pick.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }
}

impl RenderOnce for ActionMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let rows = action_rows(
            self.actions,
            self.opened.highlighted,
            |index| crate::child_id(&id, format!("action-{index}")),
            &self.on_pick,
            &self.on_close,
            cx,
        );
        menu(rows, self.opened.focus, self.on_close, cx)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
