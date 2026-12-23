use gpui::prelude::*;

use super::DiffStat;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("diff_stat", "gallery", || {
            crate::Gallery::new("DiffStat")
                .section(
                    "Counts",
                    [
                        ("Both", (12, 3)),
                        ("Added only", (52, 0)),
                        ("Removed only", (0, 64)),
                        ("Nothing", (0, 0)),
                    ]
                    .map(|(label, (added, removed))| {
                        (label, DiffStat::new(added, removed).into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(640., 200.),
    ]
}
