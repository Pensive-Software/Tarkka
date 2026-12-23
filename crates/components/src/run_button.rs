//! The title bar's Run button: a split button that runs the chosen configuration, with a chevron
//! that asks to open a picker for another. While it runs, stop and restart take play's and the
//! chevron's places. Once a configuration has run, a log segment opens its log, drawn red with
//! the outline after a failed run.

use std::rc::Rc;

use gpui::{AnyElement, App, ElementId, SharedString, Window, deferred, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use crate::{
    Callback, FadeText, Icon, IconName, Opened, Tone, callback,
    hover::{TracksHover as _, hover_state},
    menu::{Leading, OpensMenu as _, menu, menu_divider, menu_row, menu_section, pick},
};

/// Where the last run got to.
#[derive(Clone, Debug, PartialEq)]
pub enum RunState {
    /// Not run yet, so there's no log.
    Idle,
    /// Running for `elapsed`, such as 0:42.
    Running {
        elapsed: SharedString,
    },
    /// Finished or stopped.
    Ended,
    Failed,
}

/// What a click on the Run button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAction {
    Run,
    Stop,
    Restart,
    OpenLog,
    /// Picks the configuration at this index.
    Choose(usize),
    EditConfigs,
}

/// A configuration the picker lists.
pub struct RunChoice {
    pub name: SharedString,
    pub command: SharedString,
    /// The user's own, which the picker lists under Local after the project's.
    pub local: bool,
}

#[derive(IntoElement)]
pub struct RunButton {
    choices: Vec<RunChoice>,
    selected: Option<usize>,
    state: RunState,
    opened: Option<Opened>,
    notice: Option<AnyElement>,
    outcome: Tone,
    on_action: Option<Callback<RunAction>>,
    on_open: Option<Callback<()>>,
    on_close: Option<Callback<()>>,
}

impl RunButton {
    /// Named after the selected choice, or Run when there's none.
    pub fn new(choices: Vec<RunChoice>, selected: Option<usize>) -> Self {
        Self {
            choices,
            selected,
            state: RunState::Idle,
            opened: None,
            notice: None,
            outcome: Tone::Neutral,
            on_action: None,
            on_open: None,
            on_close: None,
        }
    }

    pub fn state(mut self, state: RunState) -> Self {
        self.state = state;
        self
    }

    /// Shows the picker open, or closed for `None`. Its owner keeps whether it's open. The row
    /// after the choices is Edit run configurations. It never shows while a run is going.
    pub fn opened(mut self, opened: Option<Opened>) -> Self {
        self.opened = opened;
        self
    }

    /// Called on a click on the chevron while the picker is closed.
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called to close the picker: on a click outside it, and after a row is picked.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// Shown under the button, such as a notice about clicking it.
    pub fn notice(mut self, notice: Option<AnyElement>) -> Self {
        self.notice = notice;
        self
    }

    /// How its last use went, shown on it for a moment as an outline in the tone's hue.
    pub fn outcome(mut self, outcome: Tone) -> Self {
        self.outcome = outcome;
        self
    }

    pub fn on_action(
        mut self,
        handler: impl Fn(RunAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RunButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let running = matches!(self.state, RunState::Running { .. });
        let opened = self.opened.filter(|_| !running);
        let open = opened.is_some();
        let name = self
            .selected
            .and_then(|index| self.choices.get(index))
            .map_or(SharedString::from("Run"), |choice| choice.name.clone());
        let act = |action: RunAction, on_action: &Option<Callback<RunAction>>| {
            let on_action = on_action.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                if let Some(handler) = &on_action {
                    handler(action, window, cx)
                }
            }
        };
        let menu = opened.map(|opened| {
            let mut rows: Vec<AnyElement> = Vec::new();
            if self.choices.is_empty() {
                rows.push(menu_section("Saved", cx));
                rows.push(
                    div()
                        .px_2()
                        .h(cx.density().row_height)
                        .flex()
                        .items_center()
                        .text_color(cx.theme().colors.text_faint)
                        .child("No saved configurations")
                        .into_any_element(),
                );
            }
            let count = self.choices.len();
            let mut section = None;
            for (index, choice) in self.choices.into_iter().enumerate() {
                if section != Some(choice.local) {
                    section = Some(choice.local);
                    let name = if choice.local { "Local" } else { "Project" };
                    rows.push(menu_section(name, cx));
                }
                let id = ElementId::from(("run-choice", index));
                let pointed = hover_state(&id, window, cx);
                let hovered = opened.highlighted == Some(index) || *pointed.read(cx);
                let leading = if self.selected == Some(index) {
                    Leading::Check
                } else {
                    Leading::Blank
                };
                let name = choice.name.clone();
                rows.push(
                    menu_row(id, leading, hovered, cx)
                        .track_hover(pointed)
                        .debug_selector(move || format!("run-config:{name}"))
                        .child(div().flex_none().child(choice.name))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(cx.theme().fonts.code.clone())
                                .typeset(cx.density().small)
                                .text_color(cx.theme().colors.text_faint)
                                .child(FadeText::new(
                                    choice.command,
                                    match hovered {
                                        true => |colors| colors.surface_selected,
                                        false => |colors| colors.surface_raised,
                                    },
                                )),
                        )
                        .on_click(pick(
                            RunAction::Choose(index),
                            &self.on_action,
                            &self.on_close,
                        ))
                        .into_any_element(),
                );
            }
            rows.push(menu_divider(cx));
            rows.push(
                menu_row(
                    "edit",
                    Leading::Icon(IconName::FileCog),
                    opened.highlighted == Some(count),
                    cx,
                )
                .debug_selector(|| "run-edit".into())
                .child("Edit run configurations")
                .on_click(pick(
                    RunAction::EditConfigs,
                    &self.on_action,
                    &self.on_close,
                ))
                .into_any_element(),
            );
            menu(rows, opened.focus, self.on_close.clone(), cx).into_any_element()
        });
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let failed = self.state == RunState::Failed;
        let edge = if failed {
            Tone::Error.outline(colors)
        } else {
            colors.border
        };
        let segment = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || format!("run-{id}"))
                .flex()
                .items_center()
                .justify_center()
                .w(dp(24.))
                .border_l_1()
                .border_color(edge)
                .when(id != "log", |segment| segment.rounded_r(density.radius_md))
        };
        let go = div()
            .id("go")
            .debug_selector(|| "run".into())
            .flex()
            .items_center()
            .gap_1p5()
            .pl_2()
            .pr_2p5()
            .rounded_l(density.radius_md)
            .hover(|go| go.bg(colors.surface_selected))
            .child(match &self.state {
                RunState::Running { .. } => Icon::new(IconName::Square)
                    .size(IconSize::Small)
                    .color(colors.diff_removed),
                _ => Icon::new(IconName::Play)
                    .size(IconSize::Medium)
                    .color(colors.diff_added),
            })
            .child({
                let shown = name.clone();
                div()
                    .debug_selector(move || format!("run-name:{shown}"))
                    .child(name)
            })
            .when_some(
                match &self.state {
                    RunState::Running { elapsed } => Some(elapsed.clone()),
                    _ => None,
                },
                |go, elapsed| {
                    go.child(
                        div()
                            .font_family(theme.fonts.code.clone())
                            .text_color(colors.text_faint)
                            .child(elapsed),
                    )
                },
            )
            .on_click(act(
                if running {
                    RunAction::Stop
                } else {
                    RunAction::Run
                },
                &self.on_action,
            ));
        let log = (self.state != RunState::Idle).then(|| {
            segment("log")
                .child(
                    Icon::new(IconName::ScrollText)
                        .exact_size(dp(13.))
                        .color(if failed {
                            colors.diff_removed
                        } else {
                            colors.text_muted
                        }),
                )
                .hover(|log| log.bg(colors.surface_selected))
                .on_click(act(RunAction::OpenLog, &self.on_action))
        });
        let pick = if running {
            segment("restart")
                .child(Icon::new(IconName::RotateCcw).size(IconSize::Small))
                .hover(|restart| restart.bg(colors.surface_selected))
                .on_click(act(RunAction::Restart, &self.on_action))
        } else {
            segment("pick")
                .opens_menu(open, |colors| colors.surface_selected, self.on_open, cx)
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::Small)
                        .color(if open { colors.text } else { colors.text_faint }),
                )
        };
        let button = div()
            .id("run")
            .when(failed, |button| {
                button.debug_selector(|| "run-failed".into())
            })
            .relative()
            .flex()
            .flex_none()
            .h(dp(28.))
            .rounded(density.radius_md)
            .border_1()
            .bg(colors.surface_raised)
            .typeset(density.small)
            .text_color(colors.text)
            .whitespace_nowrap()
            .child(go)
            .children(log)
            .child(pick)
            .children(menu)
            .children(self.notice.map(|notice| {
                div()
                    .absolute()
                    .top_full()
                    .right_0()
                    .mt_1p5()
                    .child(deferred(notice).priority(1))
            }));
        let id = ElementId::Name("run".into());
        crate::outcome::outline(button, &id, Some(edge), self.outcome, window, cx)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::TitleBar;

    /// `run` in a title bar under its own `id`, so no two share the button's state.
    fn bar(id: &'static str, run: RunButton) -> AnyElement {
        div()
            .id(id)
            .w(dp(640.))
            .child(TitleBar::new(None).controls(true).run(run))
            .into_any_element()
    }

    fn choices() -> Vec<RunChoice> {
        [
            ("tarkka", "cargo run", false),
            (
                "demo",
                "cargo run -p tarkka --features demo -- --size 1280x800",
                false,
            ),
            ("mocks", "cargo mocks", false),
            ("trace", "RUST_LOG=debug cargo run", true),
        ]
        .map(|(name, command, local)| RunChoice {
            name: name.into(),
            command: command.into(),
            local,
        })
        .into()
    }
    vec![
        mock::Mock::component("run_button", "gallery", || {
            crate::Gallery::new("RunButton")
                .section(
                    "States",
                    [
                        ("Idle", RunState::Idle),
                        (
                            "Running",
                            RunState::Running {
                                elapsed: "0:42".into(),
                            },
                        ),
                        ("Ended", RunState::Ended),
                        ("Failed", RunState::Failed),
                    ]
                    .map(|(label, state)| {
                        (
                            label,
                            bar(label, RunButton::new(choices(), Some(0)).state(state)),
                        )
                    }),
                )
                .section(
                    "Outcome",
                    [(
                        "A hint",
                        bar(
                            "hint",
                            RunButton::new(choices(), Some(0)).outcome(Tone::Warning),
                        ),
                    )],
                )
                .section(
                    "Nothing saved",
                    [("", bar("nothing-saved", RunButton::new(Vec::new(), None)))],
                )
                .into_any_element()
        })
        .size(800., 760.),
        mock::Mock::component("run_button", "picker", || {
            crate::Gallery::new("RunButton")
                .section(
                    "Picker open, with demo hovered",
                    [(
                        "",
                        bar(
                            "picker",
                            RunButton::new(choices(), Some(0))
                                .opened(Some(Opened::highlighting(Some(1)))),
                        ),
                    )],
                )
                .into_any_element()
        })
        .size(800., 480.),
    ]
}
