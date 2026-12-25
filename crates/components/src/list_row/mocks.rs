use gpui::{AnyElement, div, prelude::*};
use theme::{IconSize, dp};

use super::{ListRow, ListRowHighlight, RowPlace};
use crate::{
    DiffStat, FileIcon, IconName, RingFill, StatusMark, StatusRing, Tone, Tooltip, gallery::Panel,
};

fn tree() -> Vec<ListRow> {
    let folder = |id: &'static str, name: &'static str, depth, open| {
        ListRow::new(id, name).depth(depth).disclosure(open).muted()
    };
    let file = |id: &'static str, name: &'static str, depth| ListRow::new(id, name).depth(depth);
    vec![
        folder("assets", "assets", 0, false),
        folder("crates", "crates", 0, true)
            .trailing(StatusMark::Dot(|colors| colors.diff_modified)),
        folder("src", "components/src", 1, true)
            .trailing(StatusMark::Dot(|colors| colors.diff_modified)),
        file("icon", "icon.rs", 2),
        file("palette", "palette.rs", 2)
            .label_color(|colors| colors.diff_modified)
            .selected(true),
        file("stepper", "stepper.rs", 2).label_color(|colors| colors.diff_added),
        file("toggle", "toggle.rs", 2).hovered(true),
        folder("theme", "theme", 1, false),
        file("cargo", "Cargo.toml", 1),
        folder("target", "target", 0, false).dimmed(true),
        file("lock", "Cargo.lock", 0)
            .trailing(StatusMark::Letter('M', |colors| colors.diff_modified)),
        file("readme", "README.md", 0),
    ]
}

/// The selected row's fill and guide, drawn apart from it.
fn sliding() -> AnyElement {
    let at = RowPlace { row: 2., depth: 1 };
    let file = |name: &'static str| {
        ListRow::new(name, name)
            .narrow()
            .without_fill()
            .leading(FileIcon::file(name, "rust"))
            .trailing(DiffStat::new(12, 3))
    };
    div()
        .relative()
        .child(ListRowHighlight::fill(at))
        .child(
            ListRow::new("rules", "rules")
                .narrow()
                .disclosure(true)
                .muted(),
        )
        .child(file("old_rules.rs").depth(1).crossed_out(true))
        .child(file("late_train.rs").depth(1).selected(true))
        .child(file("tides.rs"))
        .child(ListRowHighlight::guide(at))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("list_row", "gallery", || {
            let file = |id: &'static str, name: &'static str, fill| {
                ListRow::new(id, name)
                    .leading(StatusRing::new("ring", fill).color(|colors| colors.diff_modified))
                    .trailing(DiffStat::new(4, 1))
            };
            let column = |rows: Vec<ListRow>| Panel::new(dp(256.), rows).into_any_element();
            crate::Gallery::new("ListRow")
                .section(
                    "States",
                    [
                        (
                            "Resting",
                            column(vec![file("a", "palette.rs", RingFill::Full)]),
                        ),
                        (
                            "Hovered",
                            column(vec![file("b", "palette.rs", RingFill::Empty).hovered(true)]),
                        ),
                        (
                            "Selected",
                            column(vec![file("c", "palette.rs", RingFill::Full).selected(true)]),
                        ),
                    ],
                )
                .section(
                    "A label with no room fades into the row",
                    [("Resting, hovered and selected", {
                        let long =
                            |id| file(id, "too_long_for_the_row_it_is_in.rs", RingFill::Full);
                        column(vec![
                            long("m"),
                            long("n").hovered(true),
                            long("o").selected(true),
                        ])
                    })],
                )
                .section(
                    "Nested, with guides",
                    [(
                        "Folders and files",
                        column(vec![
                            ListRow::new("d", "crates/ui/src").disclosure(true).muted(),
                            ListRow::new("e", "palette")
                                .depth(1)
                                .disclosure(true)
                                .muted(),
                            file("f", "fuzzy.rs", RingFill::Empty).depth(2),
                            file("g", "root.rs", RingFill::Empty).depth(1),
                        ]),
                    )],
                )
                .section(
                    "In a narrow sidebar",
                    [
                        (
                            "Levels step in by less",
                            column(vec![
                                ListRow::new("p", "ui/src")
                                    .narrow()
                                    .disclosure(true)
                                    .muted(),
                                ListRow::new("q", "project")
                                    .narrow()
                                    .depth(1)
                                    .disclosure(true)
                                    .muted(),
                                file("r", "header.rs", RingFill::Checked)
                                    .narrow()
                                    .depth(2)
                                    .muted(),
                                file("s", "mod.rs", RingFill::Half)
                                    .narrow()
                                    .depth(2)
                                    .selected(true),
                                ListRow::new("t", "reading")
                                    .narrow()
                                    .depth(1)
                                    .disclosure(false)
                                    .muted(),
                            ]),
                        ),
                        (
                            "With the folder each is in",
                            column(vec![
                                file("u", "mod.rs", RingFill::Empty).detail("project"),
                                file("v", "mod.rs", RingFill::Half)
                                    .detail("reading")
                                    .selected(true),
                                file("w", "mod.rs", RingFill::Empty)
                                    .detail("project/changes_panel/timeline"),
                            ]),
                        ),
                        (
                            "The highlight drawn apart, to slide",
                            Panel::new(dp(256.), [sliding()]).into_any_element(),
                        ),
                    ],
                )
                .section(
                    "A project's tree",
                    [
                        ("Status as color, a letter on Cargo.lock", column(tree())),
                        (
                            "Without guides",
                            column(tree().into_iter().map(|row| row.guides(false)).collect()),
                        ),
                    ],
                )
                .section(
                    "Large",
                    [(
                        "Selected and resting",
                        column(vec![
                            file("k", "Quick reviews", RingFill::Full)
                                .large()
                                .selected(true),
                            file("l", "Not reviewed yet", RingFill::Full).large(),
                        ]),
                    )],
                )
                .section(
                    "With a tooltip below",
                    [(
                        "Hovered, path shown",
                        div()
                            .h(dp(64.))
                            .child(column(vec![
                                file("j", "row.rs", RingFill::Full).hovered(true).below(
                                    Tooltip::new("crates/components/src/palette/row.rs")
                                        .shortcut("Copy", "Ctrl Shift C"),
                                ),
                            ]))
                            .into_any_element(),
                    )],
                )
                .section(
                    "With a field for its name",
                    [
                        ("Naming", Tone::Neutral),
                        ("Hint", Tone::Warning),
                        ("Refused", Tone::Error),
                    ]
                    .map(|(name, tone)| {
                        let field = ListRow::new(name, "")
                            .depth(1)
                            .disclosure_space()
                            .leading(crate::Icon::new(IconName::File).size(IconSize::Medium))
                            .field("row.rs", tone);
                        (name, column(vec![field]))
                    }),
                )
                .into_any_element()
        })
        .size(960., 1720.),
    ]
}
