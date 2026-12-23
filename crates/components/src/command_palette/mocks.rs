//! The palette's gallery: one palette with a row of each kind. Its menu is drawn by the title
//! bar's gallery.

use std::iter::once;

use gpui::{AnyElement, div, prelude::*};
use mock::Mock;
use theme::{DensityPreset, dp};

use super::{CommandPalette, KeyHint, PaletteChip, PaletteEntry, PaletteSection, TrailingText};
use crate::{ConfirmButton, ConfirmState, IconName, SegmentedControl, Select, Toggle};

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        Mock::component("command_palette", "gallery", gallery).size(640., 680.),
        Mock::new("command_palette", "gallery_dense", |_, cx| {
            cx.set_global(DensityPreset::Dense.density());
            mock::element_view(cx, gallery)
        })
        .size(640., 680.),
    ]
}

fn gallery() -> AnyElement {
    let palette = CommandPalette::new()
        .overlay()
        .tabs(["All", "Active", "Commands"], None)
        .chip(PaletteChip::new("project:").value("harbor").removable())
        .query("fix")
        .section(PaletteSection::new(
            "A tile, an icon or neither",
            [
                PaletteEntry::new("harbor")
                    .tile("H")
                    .detail("~/code/harbor")
                    .trailing(TrailingText::new("morgan/ui-scaling").code())
                    .when("26m"),
                PaletteEntry::new("Open folder…")
                    .icon(IconName::Folder)
                    .kbd("Ctrl O"),
                PaletteEntry::new("Only a label"),
            ],
        ))
        .section(PaletteSection::new(
            "Code, matches and details",
            [
                PaletteEntry::new("morgan/fix-locale-fallback")
                    .icon(IconName::GitBranch)
                    .code()
                    .matches(once(7..10))
                    .detail("harbor"),
                PaletteEntry::new("Go to line 128")
                    .icon(IconName::CornerDownRight)
                    .code_detail(".child(self.status)"),
            ],
        ))
        .section(worktrees())
        .section(PaletteSection::new(
            "Descriptions and controls",
            described(),
        ))
        .section(PaletteSection::ruled([
            PaletteEntry::new("Under a rule").icon(IconName::Plus)
        ]))
        .selected(6);
    div()
        .flex()
        .justify_center()
        .pt_8()
        .child(palette)
        .into_any_element()
}

/// Rows with a control that shows on hover, the second asking before it deletes, and colored text
/// at their ends.
fn worktrees() -> PaletteSection {
    let worktree =
        |branch: &'static str| PaletteEntry::new(branch).icon(IconName::FolderGit2).code();
    let delete = |id: &'static str| ConfirmButton::new(id, IconName::Trash2, "Delete?");
    let commits = |count: &'static str, icon| TrailingText::new(count).icon(icon);
    PaletteSection::new(
        "Hover controls and trailing text",
        [
            worktree("fix/tooltip-clip")
                .hover_control(delete("hidden"))
                .trailing(commits("3", IconName::ArrowDownToLine).color(|colors| colors.accent_fg))
                .trailing(commits("1", IconName::ArrowUpFromLine).color(|colors| colors.diff_added))
                .when("5h"),
            worktree("agent/settings-search")
                .hover_control(delete("asking").state(ConfirmState::Armed))
                .show_control()
                .trailing(TrailingText::new("3 uncommitted").color(|colors| colors.diff_modified))
                .trailing(TrailingText::new("Not pushed"))
                .when("1h")
                .hints([
                    KeyHint::new("Enter", "Delete"),
                    KeyHint::new("Esc", "Cancel"),
                ]),
        ],
    )
    .aside("An aside")
}

fn described() -> [PaletteEntry; 3] {
    [
        PaletteEntry::new("Line numbers")
            .description("Which line numbers the diff shows")
            .control(SegmentedControl::new(
                "line-numbers",
                ["Off", "New file", "Both"],
                1,
            )),
        PaletteEntry::new("Density")
            .description("Calm has larger text and 30 px rows")
            .control(Select::new("density", "Calm")),
        PaletteEntry::new("Dotfiles")
            .description("Files and folders whose names start with a dot")
            .control(Toggle::new("dotfiles", true)),
    ]
}

/// As a menu under the control that opened it: a short field, a few rows, and its commands under
/// a rule.
pub(crate) fn menu() -> CommandPalette {
    let branch = |name: &str, when: &str| {
        PaletteEntry::new(name.to_string())
            .icon(IconName::GitBranch)
            .code()
            .when(when.to_string())
    };
    let remote = |name: &str, when: &str| branch(name, when).icon(IconName::Cloud);
    CommandPalette::new()
        .menu(dp(460.))
        .placeholder("Search branches")
        .section(PaletteSection::new(
            "Local",
            [
                branch("morgan/gui-tooltips", "1d").trailing(
                    TrailingText::new("2")
                        .icon(IconName::ArrowUpFromLine)
                        .color(|colors| colors.diff_added),
                ),
                branch("fix/crash-on-resize", "1w").trailing(TrailingText::new("Remote deleted")),
                branch("master", "2w").trailing(
                    TrailingText::new("12")
                        .icon(IconName::ArrowDownToLine)
                        .color(|colors| colors.accent_fg),
                ),
            ],
        ))
        .section(
            PaletteSection::new(
                "Remote",
                [
                    remote("origin/release/1.9", "2d"),
                    remote("origin/agent/color-roles", "1w"),
                ],
            )
            .aside("Fetched 4m ago"),
        )
        .section(PaletteSection::ruled([
            PaletteEntry::new("New branch…").icon(IconName::Plus)
        ]))
        .selected(0)
}
