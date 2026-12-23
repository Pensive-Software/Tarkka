use gpui::prelude::*;

use super::Avatar;

const NAMES: [&str; 8] = [
    "leif", "ragna", "maren", "kaito", "amal", "wanda", "vera", "piotr",
];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("avatar", "gallery", || {
            crate::Gallery::new("Avatar")
                .section(
                    "20 px",
                    NAMES.map(|name| (name, Avatar::new(name).into_any_element())),
                )
                .section(
                    "16 px",
                    NAMES.map(|name| (name, Avatar::new(name).small().into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 290.),
    ]
}
