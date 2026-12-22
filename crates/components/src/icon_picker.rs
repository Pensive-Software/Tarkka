//! A menu of icons and the colors to draw them in, for telling things the user made apart.

use std::rc::Rc;

use gpui::{App, Div, ElementId, FocusHandle, Stateful, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, dp};

use crate::{
    Callback, Icon, IconName, callback,
    menu::{menu, menu_divider, pick},
};

/// How many go on each line, icons and colors alike.
const ACROSS: usize = 8;
const CELL: Dp = dp(28.);
const SWATCH: Dp = dp(14.);

#[derive(IntoElement)]
pub struct IconPicker {
    icons: &'static [IconName],
    colors: &'static [ColorRole],
    icon: Option<usize>,
    color: usize,
    focus: Option<FocusHandle>,
    on_icon: Option<Callback<usize>>,
    on_color: Option<Callback<usize>>,
    on_close: Option<Callback<()>>,
}

impl IconPicker {
    /// Picks from `icons` in one of `colors`, with the ones at `icon` and `color` picked now. It
    /// opens under its parent, which must be `relative`.
    pub fn new(
        icons: &'static [IconName],
        colors: &'static [ColorRole],
        icon: Option<usize>,
        color: usize,
    ) -> Self {
        Self {
            icons,
            colors,
            icon,
            color,
            focus: None,
            on_icon: None,
            on_color: None,
            on_close: None,
        }
    }

    /// Focused while it's open.
    pub fn focus(mut self, focus: Option<FocusHandle>) -> Self {
        self.focus = focus;
        self
    }

    pub fn on_icon(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_icon = Some(Rc::new(handler));
        self
    }

    pub fn on_color(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_color = Some(Rc::new(handler));
        self
    }

    /// Called on a click outside it. Picking leaves it open, to try a few.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }
}

/// One thing to pick, filled when it's `picked`.
fn cell(
    id: impl Into<ElementId>,
    index: usize,
    picked: bool,
    on_pick: &Option<Callback<usize>>,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let fill = colors.surface_selected;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(CELL)
        .rounded(cx.density().radius_sm)
        .when(picked, |cell| cell.bg(colors.border))
        .when(!picked, |cell| cell.hover(|cell| cell.bg(fill)))
        .on_click(pick(index, on_pick, &None))
}

impl RenderOnce for IconPicker {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let shown = self.colors[self.color](colors);
        let line = || div().flex();
        let icons = self.icons.chunks(ACROSS).enumerate().map(|(row, icons)| {
            line()
                .children(icons.iter().enumerate().map(|(column, &icon)| {
                    let index = row * ACROSS + column;
                    let picked = self.icon == Some(index);
                    let name: &str = icon.into();
                    cell(("icon", index), index, picked, &self.on_icon, cx)
                        .debug_selector(|| format!("icon:{name}"))
                        .child(Icon::new(icon).size(IconSize::Large).color(if picked {
                            shown
                        } else {
                            colors.text_muted
                        }))
                }))
                .into_any_element()
        });
        let swatches = line().children(self.colors.iter().enumerate().map(|(index, color)| {
            cell(
                ("color", index),
                index,
                self.color == index,
                &self.on_color,
                cx,
            )
            .child(div().size(SWATCH).rounded_full().bg(color(colors)))
        }));
        let rows: Vec<_> = icons
            .chain([menu_divider(cx), swatches.into_any_element()])
            .collect();
        menu(rows, self.focus, self.on_close, cx)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    const ICONS: &[IconName] = &[
        IconName::Filter,
        IconName::Folder,
        IconName::Tag,
        IconName::User,
        IconName::Eye,
        IconName::Star,
        IconName::Bug,
        IconName::Zap,
        IconName::Rocket,
        IconName::Shield,
    ];
    const COLORS: &[ColorRole] = &[
        |colors| colors.text_muted,
        |colors| colors.accent_fg,
        |colors| colors.diff_added,
        |colors| colors.diff_removed,
    ];
    vec![
        mock::Mock::component("icon_picker", "gallery", || {
            let picker = |icon, color| {
                // Room for the menu, which hangs under its control.
                div()
                    .relative()
                    .w(dp(250.))
                    .h(dp(130.))
                    .child(
                        div()
                            .relative()
                            .h(dp(4.))
                            .child(IconPicker::new(ICONS, COLORS, icon, color)),
                    )
                    .into_any_element()
            };
            crate::Gallery::new("IconPicker")
                .section(
                    "States",
                    [
                        ("Picked", picker(Some(1), 2)),
                        ("An icon that isn't one of these", picker(None, 0)),
                    ],
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
