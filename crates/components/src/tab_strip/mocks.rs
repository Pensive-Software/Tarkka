use gpui::prelude::*;

use super::TabStrip;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("tab_strip", "gallery", || {
            const TABS: [&str; 3] = ["All", "Active", "Commands"];
            let selections = [
                ("All", Some(0)),
                ("Active", Some(1)),
                ("Commands", Some(2)),
                ("None, a keyword is narrowing", None),
            ];
            crate::Gallery::new("TabStrip")
                .section(
                    "Selected",
                    selections.map(|(label, selected)| {
                        (
                            label,
                            TabStrip::new(label, TABS, selected).into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(960., 200.),
    ]
}
