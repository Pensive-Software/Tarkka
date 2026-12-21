//! A dropdown: the current value and a chevron. A click asks to open a menu of the options with a
//! check on the current one. While it's open, a click anywhere outside the menu asks to close it.

use std::rc::Rc;

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset};

use crate::{
    Callback, Icon, IconName, Opened, callback,
    menu::{Leading, MIN_WIDTH, menu, menu_divider, menu_row, menu_section, pick},
};

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    value: SharedString,
    options: Vec<SharedString>,
    selected: Option<usize>,
    sections: Vec<(usize, SharedString)>,
    actions: Vec<(IconName, SharedString)>,
    opened: Option<Opened>,
    on_choose: Option<Callback<usize>>,
    on_action: Option<Callback<usize>>,
    on_open: Option<Callback<()>>,
    on_close: Option<Callback<()>>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            options: Vec::new(),
            selected: None,
            sections: Vec::new(),
            actions: Vec::new(),
            opened: None,
            on_choose: None,
            on_action: None,
            on_open: None,
            on_close: None,
        }
    }

    /// What the menu lists, and which of them is the current value.
    pub fn options(
        mut self,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: Option<usize>,
    ) -> Self {
        self.options = options.into_iter().map(Into::into).collect();
        self.selected = selected;
        self
    }

    /// Names runs of options in the menu, each with the index of the first option under it.
    pub fn sections(mut self, sections: Vec<(usize, SharedString)>) -> Self {
        self.sections = sections;
        self
    }

    /// Lists actions under the options, such as duplicating the current one.
    pub fn actions(mut self, actions: Vec<(IconName, SharedString)>) -> Self {
        self.actions = actions;
        self
    }

    /// Called with the index of the action picked from the menu.
    pub fn on_action(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// Shows the menu open, or closed for `None`. Its owner keeps whether it's open.
    pub fn opened(mut self, opened: Option<Opened>) -> Self {
        self.opened = opened;
        self
    }

    /// Called on a click while it's closed.
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called to close it: on a click outside the menu, and after an option or action is picked.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// Called with the index of the option picked from the menu.
    pub fn on_choose(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Select {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opened = self.opened.filter(|_| !self.options.is_empty());
        let open = opened.is_some();
        let menu = opened.map(|opened| {
            let mut rows = Vec::new();
            for (index, option) in self.options.into_iter().enumerate() {
                let leading = if self.selected == Some(index) {
                    Leading::Check
                } else {
                    Leading::Blank
                };
                if let Some((_, name)) = self.sections.iter().find(|(start, _)| *start == index) {
                    rows.push(menu_section(name.clone(), cx));
                }
                rows.push(
                    menu_row(index, leading, opened.highlighted == Some(index), cx)
                        .child(option)
                        .on_click(pick(index, &self.on_choose, &self.on_close))
                        .into_any_element(),
                );
            }
            if !self.actions.is_empty() {
                rows.push(menu_divider(cx));
            }
            for (index, (icon, label)) in self.actions.into_iter().enumerate() {
                rows.push(
                    menu_row(("action", index), Leading::Icon(icon), false, cx)
                        .child(label)
                        .on_click(pick(index, &self.on_action, &self.on_close))
                        .into_any_element(),
                );
            }
            menu(rows, opened.focus, self.on_close, cx)
        });
        let colors = &cx.theme().colors;
        let density = cx.density();
        div()
            .debug_selector(|| format!("select:{}", self.id))
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_2()
            .min_w(MIN_WIDTH)
            .h(density.row_height)
            .pl_2p5()
            .pr_2()
            .rounded(density.radius_md)
            .border_1()
            .border_color(if open {
                colors.text_faint
            } else {
                colors.border
            })
            .bg(colors.surface_raised)
            .hover(|select| select.bg(colors.surface_selected))
            .text_color(colors.text)
            .typeset(density.body)
            .whitespace_nowrap()
            .child(self.value)
            .child(
                Icon::new(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size(IconSize::Medium)
                .color(if open {
                    colors.text_muted
                } else {
                    colors.text_faint
                }),
            )
            .children(menu)
            // While it's open, a click here is outside the menu, which closes it.
            .when_some(self.on_open.filter(|_| !open), |select, on_open| {
                select.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_open((), window, cx)
                })
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    const FONTS: [&str; 4] = ["From the theme", "Inter", "Geist", "System UI"];
    vec![
        mock::Mock::component("select", "gallery", || {
            crate::Gallery::new("Select")
                .section(
                    "Values",
                    ["Edge bar", "Calm", "Tarkka Dark"]
                        .map(|value| (value, Select::new(value, value).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 200.),
        mock::Mock::component("select", "open", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with Inter hovered",
                    [(
                        "",
                        Select::new("font", FONTS[0])
                            .options(FONTS, Some(0))
                            .opened(Some(Opened::highlighting(Some(1))))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 360.),
        mock::Mock::component("select", "sections", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with a section",
                    [(
                        "",
                        Select::new("code-colors", "From the theme")
                            .options(
                                [
                                    "From the theme",
                                    "Tarkka Dark",
                                    "Tarkka Light",
                                    "Tarkka Paper",
                                ],
                                Some(0),
                            )
                            .sections(vec![(2, "Made for light themes".into())])
                            .opened(Some(Opened::highlighting(Some(1))))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 400.),
        mock::Mock::component("select", "actions", || {
            crate::Gallery::new("Select")
                .section(
                    "Open, with an action",
                    [(
                        "",
                        Select::new("theme", "Tarkka Dark")
                            .options(["Tarkka Dark", "Tarkka Light", "Tarkka Paper"], Some(0))
                            .actions(vec![(IconName::Copy, "Duplicate Tarkka Dark".into())])
                            .opened(Some(Opened::default()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(480., 400.),
    ]
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests click at window pixels")]
mod tests;
