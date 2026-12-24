use gpui::{div, prelude::*};
use theme::dp;

use super::KeyList;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("key_list", "gallery", || {
            let rows = || {
                [
                    ("Next change, or the rest of a long one", vec!["Space"]),
                    ("Back", vec!["Shift Space"]),
                    ("Pick a line", vec!["↑", "↓"]),
                ]
                .map(|(label, keys)| (label.into(), keys.into_iter().map(Into::into).collect()))
            };
            crate::Gallery::new("KeyList")
                .section(
                    "One key and several",
                    [("A few keys", KeyList::new(rows()).into_any_element())],
                )
                .section(
                    "Where there's little room",
                    [(
                        "On a page 190 wide",
                        div()
                            .w(dp(190.))
                            .child(KeyList::new(rows()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(640., 560.),
    ]
}
