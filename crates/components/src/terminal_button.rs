//! The title bar's Terminal button: a split button that shows the worktree's terminal, with a
//! chevron that asks to open a menu of its terminals, to show one, end one or start another.

use std::rc::Rc;

use gpui::{AnyElement, App, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use crate::{
    Callback, Icon, IconButton, IconName, Opened, callback,
    menu::{Leading, menu, menu_divider, menu_row, menu_section, pick},
    tooltip::text_tooltip,
};

/// What a click on the Terminal button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalAction {
    /// Shows the terminal used last, or starts one when there's none.
    Show,
    /// Shows the terminal at this index.
    Choose(usize),
    /// Ends the terminal at this index.
    End(usize),
    New,
}

/// A terminal the menu lists.
pub struct TerminalChoice {
    pub title: SharedString,
    /// Whether the main view shows it.
    pub shown: bool,
}

#[derive(IntoElement)]
pub struct TerminalButton {
    branch: Option<SharedString>,
    terminals: Vec<TerminalChoice>,
    opened: Option<Opened>,
    on_action: Option<Callback<TerminalAction>>,
    on_open: Option<Callback<()>>,
    on_close: Option<Callback<()>>,
}

impl TerminalButton {
    /// For the worktree on `branch`, with its `terminals`, the one used last first. It shows
    /// pressed while the main view shows one of them.
    pub fn new(branch: Option<SharedString>, terminals: Vec<TerminalChoice>) -> Self {
        Self {
            branch,
            terminals,
            opened: None,
            on_action: None,
            on_open: None,
            on_close: None,
        }
    }

    /// Shows the menu open, or closed for `None`. Its owner keeps whether it's open. The row
    /// after the terminals is New terminal.
    pub fn opened(mut self, opened: Option<Opened>) -> Self {
        self.opened = opened;
        self
    }

    /// Called on a click on the chevron while the menu is closed.
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called to close the menu: on a click outside it, and after a row is picked.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    pub fn on_action(
        mut self,
        handler: impl Fn(TerminalAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    fn menu(&self, opened: Opened, cx: &App) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if !self.terminals.is_empty() {
            rows.push(menu_section(
                match &self.branch {
                    Some(branch) => format!("Terminals in {branch}"),
                    None => "Terminals".into(),
                },
                cx,
            ));
        }
        let colors = &cx.theme().colors;
        for (index, terminal) in self.terminals.iter().enumerate() {
            let hovered = opened.highlighted == Some(index);
            let trailing = if terminal.shown {
                div()
                    .debug_selector(move || format!("terminal-shown:{index}"))
                    .text_color(colors.text_faint)
                    .child("shown")
                    .into_any_element()
            } else {
                let on_action = self.on_action.clone();
                IconButton::new(("end", index), IconName::X)
                    .size(dp(20.))
                    .hover_fill(|colors| colors.surface_raised)
                    .tooltip("End")
                    .on_click(move |window, cx| {
                        if let Some(handler) = &on_action {
                            handler(TerminalAction::End(index), window, cx)
                        }
                    })
                    .into_any_element()
            };
            rows.push(
                menu_row(index, Leading::Icon(IconName::SquareTerminal), hovered, cx)
                    .debug_selector(move || format!("terminal-row:{index}"))
                    .pr_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(terminal.title.clone()),
                    )
                    .child(trailing)
                    .on_click(pick(
                        TerminalAction::Choose(index),
                        &self.on_action,
                        &self.on_close,
                    ))
                    .into_any_element(),
            );
        }
        if !self.terminals.is_empty() {
            rows.push(menu_divider(cx));
        }
        let new = self.terminals.len();
        rows.push(
            menu_row(
                "new",
                Leading::Icon(IconName::Plus),
                opened.highlighted == Some(new),
                cx,
            )
            .debug_selector(|| "menu-item:New terminal".into())
            .child("New terminal")
            .on_click(pick(TerminalAction::New, &self.on_action, &self.on_close))
            .into_any_element(),
        );
        menu(rows, opened.focus, self.on_close.clone(), cx).into_any_element()
    }
}

impl RenderOnce for TerminalButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let menu = self.opened.clone().map(|opened| self.menu(opened, cx));
        let open = menu.is_some();
        let pressed = self.terminals.iter().any(|terminal| terminal.shown);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let edge = if pressed {
            colors.control_outline
        } else {
            colors.border
        };
        let on_action = self.on_action.clone();
        let show = div()
            .id("show")
            .debug_selector(|| "terminal".into())
            .flex()
            .items_center()
            .px_2()
            .rounded_l(density.radius_md)
            .hover(|show| show.bg(colors.surface_selected))
            .when(pressed, |show| show.bg(colors.surface_selected))
            .child(
                Icon::new(IconName::SquareTerminal)
                    .size(IconSize::Medium)
                    .color(if pressed {
                        colors.text_strong
                    } else {
                        colors.text
                    }),
            )
            .tooltip(text_tooltip("Terminal".into()))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                if let Some(handler) = &on_action {
                    handler(TerminalAction::Show, window, cx)
                }
            });
        let chevron = div()
            .id("pick")
            .debug_selector(|| "terminal-pick".into())
            .flex()
            .items_center()
            .justify_center()
            .w(dp(24.))
            .border_l_1()
            .border_color(edge)
            .rounded_r(density.radius_md)
            .hover(|chevron| chevron.bg(colors.surface_selected))
            .when(open, |chevron| chevron.bg(colors.surface_selected))
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(IconSize::Small)
                    .color(if open { colors.text } else { colors.text_faint }),
            )
            // While it's open, a click here is outside the menu, which closes it.
            .when_some(self.on_open.filter(|_| !open), |chevron, on_open| {
                chevron.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_open((), window, cx)
                })
            });
        div()
            .id("terminal")
            .relative()
            .flex()
            .flex_none()
            .h(dp(28.))
            .rounded(density.radius_md)
            .border_1()
            .border_color(edge)
            .bg(colors.surface_raised)
            .typeset(density.small)
            .text_color(colors.text)
            .child(show)
            .child(chevron)
            .children(menu)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::{RunButton, TitleBar};

    /// `terminal` in a title bar beside Run, under its own `id`, so no two share the button's
    /// state.
    fn bar(id: &'static str, terminal: TerminalButton) -> AnyElement {
        div()
            .id(id)
            .w(dp(640.))
            .child(
                TitleBar::new(None)
                    .controls(true)
                    .terminal(terminal)
                    .run(RunButton::new(Vec::new(), None)),
            )
            .into_any_element()
    }

    fn terminals(shown: bool) -> Vec<TerminalChoice> {
        [("cargo test", shown), ("zsh", false)]
            .map(|(title, shown)| TerminalChoice {
                title: title.into(),
                shown,
            })
            .into()
    }

    fn branch() -> Option<SharedString> {
        Some("feat/command-palette".into())
    }

    vec![
        mock::Mock::component("terminal_button", "gallery", || {
            crate::Gallery::new("TerminalButton")
                .section(
                    "States",
                    [
                        ("None started", TerminalButton::new(branch(), Vec::new())),
                        ("Not shown", TerminalButton::new(branch(), terminals(false))),
                        ("Shown", TerminalButton::new(branch(), terminals(true))),
                    ]
                    .map(|(label, terminal)| (label, bar(label, terminal))),
                )
                .into_any_element()
        })
        .size(800., 460.),
        mock::Mock::component("terminal_button", "menu", || {
            crate::Gallery::new("TerminalButton")
                .section(
                    "Menu open, with the shown one hovered",
                    [(
                        "",
                        bar(
                            "menu",
                            TerminalButton::new(branch(), terminals(true))
                                .opened(Some(Opened::highlighting(Some(0)))),
                        ),
                    )],
                )
                .into_any_element()
        })
        .size(800., 400.),
        mock::Mock::component("terminal_button", "menu_empty", || {
            crate::Gallery::new("TerminalButton")
                .section(
                    "Menu open, none started",
                    [(
                        "",
                        bar(
                            "empty",
                            TerminalButton::new(branch(), Vec::new())
                                .opened(Some(Opened::highlighting(None))),
                        ),
                    )],
                )
                .into_any_element()
        })
        .size(800., 320.),
    ]
}
