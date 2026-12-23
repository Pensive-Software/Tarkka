use gpui::prelude::*;

use super::{Checkbox, Ticked};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("checkbox", "gallery", || {
            let states = [
                ("Ticked", Ticked::All),
                ("Clear", Ticked::None),
                ("Some of several", Ticked::Some),
            ];
            crate::Gallery::new("Checkbox")
                .section(
                    "States",
                    states.map(|(label, ticked)| {
                        (label, Checkbox::new(label, ticked).into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(480., 160.),
    ]
}
