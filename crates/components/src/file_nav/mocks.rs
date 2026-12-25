use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::{
    FileNavRow,
    highlight::{FileNavHighlight, NavPlace},
};
use crate::{FileIcon, gallery::Panel};

fn file_in(language: &str, name: &'static str) -> FileNavRow {
    FileNavRow::file(name, FileIcon::file(name, language), name)
}

fn tree() -> Vec<AnyElement> {
    let file = |name: &'static str, depth| file_in("rust", name).depth(depth);
    let folder = |name: &'static str, depth, open, files| {
        FileNavRow::folder(name, name, open, files).depth(depth)
    };
    let at = NavPlace { row: 5., depth: 2 };
    let rows = [
        folder("docs", 0, false, 1),
        folder("holds", 0, true, 5).current(true),
        file("mod.rs", 1).lines(4, 1),
        file("keeper.rs", 1).lines(162, 0),
        folder("rules", 1, true, 3).current(true),
        file("late_train.rs", 2)
            .lines(83, 263)
            .comments(5)
            .current(true),
        file("old_rules.rs", 2).lines(0, 64).deleted(true),
        file("a_rule_with_a_long_name.rs", 2)
            .lines(12, 3)
            .comments(1)
            .hovered(true),
        folder("sailing", 0, false, 12).comments(2),
    ];
    [FileNavHighlight::fill(at).into_any_element()]
        .into_iter()
        .chain(rows.map(IntoElement::into_any_element))
        .chain([FileNavHighlight::guide(at).into_any_element()])
        .collect()
}

fn matches() -> Vec<AnyElement> {
    let found = |name: &'static str, folder: &'static str| file_in("rust", name).in_folder(folder);
    [
        found("late_train.rs", "rules")
            .lines(83, 263)
            .current(true)
            .filled(true),
        file_in("toml", "trains.toml")
            .in_folder("config")
            .lines(2, 2),
        found("old_train.rs", "trains").lines(0, 31).deleted(true),
        found("connecting_train_alert.rs", "notices").note("Moved"),
    ]
    .map(IntoElement::into_any_element)
    .into()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("file_nav", "gallery", || {
            let list = |rows: Vec<AnyElement>| {
                Panel::new(
                    dp(280.),
                    [div().relative().flex().flex_col().children(rows)],
                )
                .into_any_element()
            };
            crate::Gallery::new("FileNav")
                .section(
                    "Lists",
                    [
                        ("A tree, reading late_train.rs", list(tree())),
                        ("What a search found", list(matches())),
                    ],
                )
                .into_any_element()
        })
        .size(720., 460.),
    ]
}
