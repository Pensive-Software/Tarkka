use gpui::{div, prelude::*};
use theme::dp;

use super::ContextMenu;
use crate::{
    IconName,
    menu::{MenuAction, Opened},
};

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
        MenuAction::new(IconName::CircleX, "Close others").keys(Some("Ctrl W".into())),
        MenuAction::new(IconName::Columns2, "Split right")
            .enabled(enabled)
            .divided(),
        MenuAction::new(IconName::Rows2, "Split down").enabled(enabled),
    ]
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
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
