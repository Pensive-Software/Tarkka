use gpui::prelude::*;

use super::KeyList;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("key_list", "gallery", || {
            let rows = [
                ("Next change, or the rest of a long one", vec!["Space"]),
                ("Back", vec!["Shift Space"]),
                ("Pick a line", vec!["↑", "↓"]),
            ]
            .map(|(label, keys)| (label.into(), keys.into_iter().map(Into::into).collect()));
            crate::Gallery::new("KeyList")
                .section(
                    "One key and several",
                    [("A few keys", KeyList::new(rows).into_any_element())],
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
