use gpui::{div, prelude::*};
use theme::dp;

use super::ActionMenu;
use crate::{IconName, Opened, menu::MenuAction};

fn pull(clean: bool, highlighted: Option<usize>) -> gpui::AnyElement {
    let why = (!clean).then_some("Commit or stash your changes first");
    let actions = [
        MenuAction::new(IconName::GitMerge, "Merge 2 commits from origin in"),
        MenuAction::new(
            IconName::GitCommitHorizontal,
            "Rebase 3 commits onto origin",
        )
        .unavailable(why),
    ];
    let menu = ActionMenu::new("pull", actions).opened(Opened::highlighting(highlighted));
    // Room for the menu, which hangs under its control.
    div()
        .relative()
        .w(dp(260.))
        .h(dp(110.))
        .child(div().relative().h(dp(4.)).child(menu))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("action_menu", "gallery", || {
            crate::Gallery::new("ActionMenu")
                .section(
                    "States",
                    [
                        ("Resting", pull(true, None)),
                        ("The first action hovered", pull(true, Some(0))),
                        ("One that can't run now", pull(false, None)),
                    ],
                )
                .into_any_element()
        })
        .size(960., 320.),
    ]
}
