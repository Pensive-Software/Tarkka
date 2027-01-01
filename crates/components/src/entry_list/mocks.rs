use gpui::{div, prelude::*};
use theme::dp;

use super::EntryList;
use crate::{Gallery, RunField, gallery::Panel};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("entry_list", "gallery", || {
            let field = |text: &'static str, focused| RunField {
                input: text.into_any_element(),
                focused,
                refused: false,
            };
            let entries = || {
                vec![
                    "build/generated".into(),
                    "/home/sam/src/clients/northwind/tooling/libraries/annotations/jetbrains-annotations-24.1.0.jar".into(),
                ]
            };
            Gallery::new("Entry list")
                .section(
                    "Entries",
                    [
                        (
                            "Some",
                            EntryList::new("some", entries()).on_remove(|_, _, _| {}),
                        ),
                        (
                            "Adding one",
                            EntryList::new("adding", entries())
                                .on_remove(|_, _, _| {})
                                .field(field("out", true), "Enter adds it"),
                        ),
                        (
                            "Adding the first",
                            EntryList::new("first", Vec::new())
                                .field(field("", false), "Enter adds it"),
                        ),
                    ]
                    .map(|(label, list)| {
                        let list = div().p_2().child(list);
                        (label, Panel::new(dp(576.), [list]).into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(640., 540.),
    ]
}
