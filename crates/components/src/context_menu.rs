//! A menu of actions on something right-clicked, each with an icon, at the pointer and above every
//! pane. It asks to close on a click outside it or on an action that's enabled.

use std::rc::Rc;

use gpui::{App, ElementId, Pixels, Point, Window, anchored, deferred, prelude::*};

use crate::{
    Callback, callback,
    menu::{MenuAction, Opened, action_rows, menu_surface},
};

#[derive(IntoElement)]
pub struct ContextMenu {
    actions: Vec<MenuAction>,
    position: Option<Point<Pixels>>,
    opened: Opened,
    on_pick: Option<Callback<usize>>,
    on_close: Option<Callback<()>>,
}

impl ContextMenu {
    /// Takes [`MenuAction`]s, or `(icon, label)` pairs for actions that are always enabled.
    pub fn new(actions: impl IntoIterator<Item = impl Into<MenuAction>>) -> Self {
        Self {
            actions: actions.into_iter().map(Into::into).collect(),
            position: None,
            opened: Opened::default(),
            on_pick: None,
            on_close: None,
        }
    }

    /// Where it opens, in the window, such as where the pointer was. Without one it sits in place,
    /// as in a gallery.
    pub fn position(mut self, position: Point<Pixels>) -> Self {
        self.position = Some(position);
        self
    }

    /// The focus it holds and the item it fills, which its owner keeps.
    pub fn opened(mut self, opened: Opened) -> Self {
        self.opened = opened;
        self
    }

    /// Called with the index of the action clicked.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }

    /// Called to close it: on a click outside it, and after an action is picked.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rows = action_rows(
            self.actions,
            self.opened.highlighted,
            ElementId::from,
            &self.on_pick,
            &self.on_close,
            cx,
        );
        let surface = menu_surface(rows, self.opened.focus, self.on_close, cx);
        match self.position {
            Some(position) => deferred(
                anchored()
                    .position(position)
                    .snap_to_window()
                    .child(surface),
            )
            .priority(2)
            .into_any_element(),
            None => surface.into_any_element(),
        }
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::div;
    use theme::dp;

    use crate::IconName;

    fn menu(actions: Vec<MenuAction>, hovered: Option<usize>) -> gpui::AnyElement {
        let menu = ContextMenu::new(actions).opened(Opened::highlighting(hovered));
        div().w(dp(200.)).child(menu).into_any_element()
    }

    fn file_actions() -> Vec<MenuAction> {
        vec![
            (IconName::File, "New file").into(),
            (IconName::Copy, "Copy path").into(),
        ]
    }

    fn grouped(enabled: bool) -> Vec<MenuAction> {
        vec![
            (IconName::X, "Close").into(),
            (IconName::CircleX, "Close others").into(),
            MenuAction::new(IconName::Columns2, "Split right")
                .enabled(enabled)
                .divided(),
            MenuAction::new(IconName::Rows2, "Split down").enabled(enabled),
        ]
    }

    vec![
        mock::Mock::component("context_menu", "gallery", || {
            crate::Gallery::new("ContextMenu")
                .section(
                    "States",
                    [
                        ("Resting", menu(file_actions(), None)),
                        ("New file hovered", menu(file_actions(), Some(0))),
                    ],
                )
                .section(
                    "Groups",
                    [
                        ("Split down hovered", menu(grouped(true), Some(3))),
                        ("Splits grayed out", menu(grouped(false), None)),
                    ],
                )
                .into_any_element()
        })
        .size(560., 480.),
    ]
}
