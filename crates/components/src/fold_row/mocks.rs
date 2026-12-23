use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::FoldRow;

fn fold(id: &'static str, lines: usize, row: fn(FoldRow) -> FoldRow) -> AnyElement {
    div()
        .w(dp(420.))
        .child(row(FoldRow::new(id, lines, 20)))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("fold_row", "gallery", || {
            let both = |row: FoldRow| row.on_down(|_, _| {}).on_up(|_, _| {});
            crate::Gallery::new("FoldRow")
                .section(
                    "In one file",
                    [
                        ("Between two changes", fold("both", 64, both)),
                        (
                            "Before the first",
                            fold("up", 31, |row| row.on_up(|_, _| {})),
                        ),
                        ("Short", fold("short", 1, |row| row)),
                    ],
                )
                .section(
                    "Quiet, for many files",
                    [
                        (
                            "Between two changes",
                            fold("quiet-both", 64, |row| {
                                row.quiet().on_down(|_, _| {}).on_up(|_, _| {})
                            }),
                        ),
                        ("Short", fold("quiet-short", 12, |row| row.quiet())),
                    ],
                )
                .into_any_element()
        })
        .size(960., 380.),
    ]
}
