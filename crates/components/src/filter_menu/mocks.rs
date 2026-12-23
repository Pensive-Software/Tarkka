use gpui::{div, prelude::*};
use theme::dp;

use super::{FilterChoice, FilterMenu};
use crate::{Avatar, Opened};

fn author(value: Option<&'static str>) -> FilterMenu {
    FilterMenu::new("author", "Author").value(value.map(Into::into))
}

fn choices() -> Vec<FilterChoice> {
    ["leif", "ragna", "maren"]
        .into_iter()
        .map(|name| FilterChoice {
            label: name.into(),
            mark: Some(Avatar::new(name).small().into_any_element()),
            chosen: name == "ragna",
        })
        .collect()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("filter_menu", "gallery", || {
            let open = author(Some("ragna")).opened(Opened::highlighting(Some(0)), choices());
            crate::Gallery::new("FilterMenu")
                .section(
                    "States",
                    [
                        ("Not set", author(None).into_any_element()),
                        ("Set", author(Some("ragna")).into_any_element()),
                        (
                            "Open",
                            // Room for the menu, which hangs under the button.
                            div()
                                .w(dp(200.))
                                .h(dp(190.))
                                .flex()
                                .items_start()
                                .child(open)
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 340.),
    ]
}
