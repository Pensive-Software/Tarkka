use gpui::prelude::*;

use super::SplitButton;
use crate::{Button, IconName, MenuAction, Opened};

fn actions() -> [MenuAction; 2] {
    [
        MenuAction::new(IconName::GitPullRequestDraft, "Convert to draft"),
        MenuAction::new(IconName::GitPullRequestClosed, "Close"),
    ]
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("split_button", "gallery", || {
            let button = || Button::new("merge", "Merge");
            crate::Gallery::new("SplitButton")
                .section(
                    "States",
                    [
                        ("Closed", SplitButton::new(button(), actions())),
                        (
                            "The button can't be pressed",
                            SplitButton::new(button().disabled(true), actions()),
                        ),
                        (
                            "Busy",
                            SplitButton::new(Button::new("merge", "Merging").busy(true), actions()),
                        ),
                        ("Nothing in the menu", SplitButton::new(button(), [])),
                        (
                            "Open, with the pointer on a row",
                            SplitButton::new(button(), actions())
                                .opened(Some(Opened::highlighting(Some(0)))),
                        ),
                    ]
                    .map(|(name, button)| (name, button.into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 320.),
    ]
}
