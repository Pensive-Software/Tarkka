use gpui::{AnyElement, App, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, dp};

use super::{LiftedTab, Tab, TabBar};
use crate::{DiffStat, FileIcon, Icon, IconName, SegmentedControl};

impl Tab {
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn close_hovered(mut self, close_hovered: bool) -> Self {
        self.close_hovered = close_hovered;
        self.hovered |= close_hovered;
        self
    }
}

fn file(name: &'static str) -> Tab {
    let language = match name {
        "Cargo.toml" => "toml",
        "README.md" => "markdown",
        "app.css" => "css",
        _ => "rust",
    };
    Tab::new(name).leading(FileIcon::file(name, language))
}

fn icon(name: IconName) -> Icon {
    Icon::new(name).size(IconSize::Medium)
}

/// The tab, alone in a bar sized to it, with an outline so its edges show.
fn alone(tab: Tab, selected: bool) -> AnyElement {
    framed(
        dp(220.),
        TabBar::new("bar", [tab]).selected(selected.then_some(0)),
    )
}

/// The tab, selected in the half of a split not used last.
fn quiet(tab: Tab) -> AnyElement {
    framed(
        dp(220.),
        TabBar::new("bar", [tab]).selected(Some(0)).quiet(true),
    )
}

#[derive(IntoElement)]
struct Framed(theme::Dp, TabBar);

impl RenderOnce for Framed {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .w(self.0)
            .border_1()
            .border_color(cx.theme().colors.border)
            .child(self.1)
    }
}

fn framed(width: theme::Dp, bar: TabBar) -> AnyElement {
    Framed(width, bar).into_any_element()
}

fn row(count: usize) -> Vec<Tab> {
    const NAMES: [&str; 14] = [
        "main_view.rs",
        "mod.rs",
        "Cargo.toml",
        "tab_bar.rs",
        "README.md",
        "density.rs",
        "colors.rs",
        "list_row.rs",
        "fade_text.rs",
        "lib.rs",
        "settings.rs",
        "saving.rs",
        "documents.rs",
        "app.css",
    ];
    NAMES[..count].iter().map(|&name| file(name)).collect()
}

fn controls() -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(DiffStat::new(12, 3))
        .child(SegmentedControl::icons(
            "mode",
            [
                IconName::FoldVertical,
                IconName::FileDiff,
                IconName::FileText,
            ],
            0,
        ))
}

fn gallery() -> AnyElement {
    let wide = dp(728.);
    crate::Gallery::new("TabBar")
        .section(
            "States",
            [
                ("Resting", alone(file("mod.rs"), false)),
                ("Hovered", alone(file("mod.rs").hovered(true), false)),
                ("Selected", alone(file("mod.rs"), true)),
                (
                    "Selected, pointer on x",
                    alone(file("mod.rs").close_hovered(true), true),
                ),
                ("Selected in the other half", quiet(file("mod.rs"))),
                (
                    "In the other half, hovered",
                    quiet(file("mod.rs").hovered(true)),
                ),
                ("Unsaved", alone(file("mod.rs").unsaved(true), false)),
                (
                    "Unsaved, hovered",
                    alone(file("mod.rs").unsaved(true).hovered(true), false),
                ),
                (
                    "Conflicted",
                    alone(
                        file("mod.rs").label_color(|colors| colors.diff_removed),
                        false,
                    ),
                ),
                ("From a commit", alone(file("mod.rs").sha("4e1a9c2"), false)),
                ("Preview", alone(file("mod.rs").preview(true), false)),
                (
                    "A long name",
                    alone(file("a_rather_long_file_name_for_a_tab.rs"), false),
                ),
                (
                    "Terminal",
                    alone(
                        Tab::new("Terminal").leading(icon(IconName::FileTerminal)),
                        false,
                    ),
                ),
                (
                    "Log viewer",
                    alone(Tab::new("Log").leading(icon(IconName::ScrollText)), false),
                ),
            ],
        )
        .section(
            "Two files of one name",
            [(
                "Each shows its folder",
                framed(
                    dp(360.),
                    TabBar::new(
                        "bar",
                        [
                            file("mod.rs").detail("project"),
                            file("mod.rs").detail("palette"),
                        ],
                    )
                    .selected(Some(0)),
                ),
            )],
        )
        .section(
            "A row",
            [
                (
                    "One tab",
                    framed(wide, TabBar::new("one", row(1)).selected(Some(0))),
                ),
                (
                    "Four tabs",
                    framed(wide, TabBar::new("four", row(4)).selected(Some(1))),
                ),
                (
                    "Fourteen, faded where more are past the edge",
                    framed(wide, TabBar::new("many", row(14)).selected(Some(2))),
                ),
                (
                    "Scrolled to a selected tab in the middle",
                    framed(wide, TabBar::new("scrolled", row(14)).selected(Some(8))),
                ),
                (
                    "With the file's controls at its end",
                    framed(
                        wide,
                        TabBar::new("controls", row(4))
                            .selected(Some(0))
                            .trailing(controls()),
                    ),
                ),
            ],
        )
        .section(
            "Dragging",
            [
                (
                    "Picked up, under the pointer",
                    div()
                        .p_2()
                        .child(LiftedTab(file("tab_bar.rs")))
                        .into_any_element(),
                ),
                (
                    "Its own row, with room where it will land",
                    framed(
                        wide,
                        TabBar::new("held", row(5))
                            .selected(Some(0))
                            .held(Some(3))
                            .landing(Some((1, dp(104.)))),
                    ),
                ),
                (
                    "The other half's row, with room for it",
                    framed(
                        wide,
                        TabBar::new("room", row(3))
                            .selected(Some(0))
                            .quiet(true)
                            .landing(Some((2, dp(104.)))),
                    ),
                ),
            ],
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![mock::Mock::component("tab_bar", "gallery", gallery).size(800., 1420.)]
}
