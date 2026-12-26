//! A terminal in the main view: a header naming what runs and where, then the shell's screen,
//! which takes the keys typed while it has focus.

mod grid;
mod keys;
mod log;
#[cfg(feature = "mocks")]
pub(crate) mod mocks;
pub(crate) mod options;

use components::{Button, ButtonStyle, Icon, IconName};
use gpui::{
    App, ClipboardKind, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, Keystroke,
    KeystrokeEvent, MouseButton, ScrollDelta, ScrollEvent, SharedString, Subscription, Window, div,
    prelude::*,
};
use model::{Desktop, Exit, Terminal, TerminalStatus, Terminals};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use grid::CursorShape;
pub(crate) use keys::bind_keys;
pub(crate) use log::RunLogView;
use options::{CTRL_KEYS, CtrlKeys};

use crate::{project::TabItem, view_callback};

pub(crate) struct TerminalView {
    terminal: Entity<Terminal>,
    focus_handle: FocusHandle,
    part_line: PartLine,
    _subscriptions: [Subscription; 3],
}

impl TerminalView {
    pub(crate) fn new(
        terminal: Entity<Terminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let observed = cx.observe(&terminal, |_, _, cx| cx.notify());
        let focused = cx.on_focus_in(&focus_handle, window, |this, _, cx| {
            let terminal = this.terminal.clone();
            Terminals::global(cx).update(cx, |terminals, cx| terminals.used(&terminal, cx));
        });
        let view = cx.entity().downgrade();
        let intercepted = cx.intercept_keystrokes(move |event, window, cx| {
            view.update(cx, |this, cx| this.intercept(event, window, cx))
                .ok();
        });
        Self {
            terminal,
            focus_handle,
            part_line: PartLine::default(),
            _subscriptions: [observed, focused, intercepted],
        }
    }

    pub(crate) fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    fn title(&self, cx: &App) -> SharedString {
        title(self.terminal.read(cx))
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.send(&event.keystroke, cx) {
            cx.stop_propagation();
        }
    }

    /// Takes a key Tarkka's shortcuts would otherwise get first, while it has the focus and the
    /// shell comes first.
    fn intercept(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let shell_first = CTRL_KEYS.get(window, cx) == CtrlKeys::Shell;
        if shell_first
            && self.focus_handle.is_focused(window)
            && keys::shell_first(&event.keystroke)
        {
            self.send(&event.keystroke, cx);
            cx.stop_propagation();
        }
    }

    /// Sends the shell what `keystroke` types, returning whether it types anything.
    fn send(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let application_cursor = self.terminal.read(cx).screen().application_cursor();
        let Some(bytes) = keys::bytes(keystroke, application_cursor) else {
            return false;
        };
        self.terminal
            .update(cx, |terminal, cx| terminal.write(&bytes, cx));
        true
    }

    /// Types the clipboard's text, marked as pasted for a program that asked to know, so a shell
    /// doesn't run each line as it arrives.
    fn paste(&mut self, _: &keys::Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx
            .read_clipboard(ClipboardKind::Standard)
            .and_then(|item| item.text())
        else {
            return;
        };
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = self.terminal.read(cx).screen().bracketed_paste();
        let text = match bracketed {
            true => format!("\x1b[200~{text}\x1b[201~"),
            false => text,
        };
        self.terminal
            .update(cx, |terminal, cx| terminal.write(text.as_bytes(), cx));
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.part_line.scroll(&self.terminal, event, window, cx);
    }

    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.restart(cx));
        window.focus(&self.focus_handle, cx);
    }

    fn render_header(&self, ended: bool, cx: &mut Context<Self>) -> Div {
        let folder = Desktop::global(cx).shown(self.terminal.read(cx).folder());
        header(IconName::SquareTerminal, self.title(cx), cx)
            .child(div().flex_1().min_w_0().truncate().child(folder))
            .when(ended, |header| {
                header.child(
                    Button::new("restart", "Restart")
                        .style(ButtonStyle::Outline)
                        .small()
                        .icon(IconName::RotateCcw)
                        .on_click(view_callback(cx, Self::restart)),
                )
            })
    }
}

/// The row atop a terminal or a log: `icon`, then `title`, then whatever the view adds, faint.
fn header(icon: IconName, title: SharedString, cx: &App) -> Div {
    let colors = &cx.theme().colors;
    let density = cx.density();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(density.row_height + dp(8.))
        .pl_3()
        .pr_2()
        .border_b_1()
        .border_color(colors.border_subtle)
        .typeset(density.small)
        .text_color(colors.text_faint)
        .child(Icon::new(icon).size(IconSize::Medium))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(colors.text_strong)
                .child(title),
        )
}

/// The part of a line a trackpad has scrolled that hasn't moved the screen yet.
#[derive(Default)]
struct PartLine(f32);

impl PartLine {
    /// Scrolls `terminal` by the whole lines that `event` completes, and keeps the rest.
    fn scroll(
        &mut self,
        terminal: &Entity<Terminal>,
        event: &ScrollEvent,
        window: &Window,
        cx: &mut App,
    ) {
        self.0 += match event.delta {
            ScrollDelta::Pixels(pixels) => pixels.y / window.line_height(),
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pages(pages) => {
                let (rows, _) = terminal.read(cx).screen().size();
                pages.y * f32::from(rows.get())
            }
        };
        let lines = self.0.trunc();
        if lines != 0. {
            self.0 -= lines;
            terminal.update(cx, |terminal, cx| terminal.scroll(lines as isize, cx));
        }
    }
}

/// What runs in `terminal`, such as the command its shell runs, or else the shell.
pub(crate) fn title(terminal: &Terminal) -> SharedString {
    terminal.title().unwrap_or_else(|| "Terminal".into())
}

/// The line under an ended shell's output that says how it ended.
fn ended(terminal: &Terminal) -> Option<SharedString> {
    let program = terminal
        .program()
        .cloned()
        .unwrap_or_else(|| "The shell".into());
    match terminal.status() {
        TerminalStatus::Starting | TerminalStatus::Running => None,
        TerminalStatus::Failed => Some("The shell didn't start".into()),
        TerminalStatus::Exited(Exit {
            signal: Some(_), ..
        }) => Some(format!("{program} was stopped").into()),
        TerminalStatus::Exited(Exit { code, .. }) => {
            Some(format!("{program} exited with {code}").into())
        }
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal = self.terminal.read(cx);
        let ended = ended(terminal);
        // An ended shell's output keeps its height, so the line under it sits right after it.
        let shown_rows = ended.as_ref().map(|_| {
            let (_, cols) = terminal.screen().size();
            let rows = terminal.screen().rows(0, cols.get());
            let rows: Vec<_> = rows.collect();
            rows.iter()
                .rposition(|row| !row.trim_end().is_empty())
                .map_or(0, |last| last + 1)
        });
        let header = self.render_header(ended.is_some(), cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let fonts = &cx.theme().fonts;
        let cursor = match self.focus_handle.is_focused(window) {
            true => CursorShape::Block,
            false => CursorShape::Outline,
        };
        let screen = div()
            .min_h_0()
            .child(grid::grid(self.terminal.clone(), cursor));
        let screen = match shown_rows {
            Some(rows) => screen
                .flex_none()
                .h(density.terminal.line_height * rows as f32),
            None => screen.flex_1(),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(colors.surface_app)
            .child(header)
            .child(
                div()
                    .id("terminal")
                    .key_context(keys::CONTEXT)
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::key_down))
                    .on_action(cx.listener(Self::paste))
                    .on_scroll(cx.listener(Self::scroll))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
                    )
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px_3()
                    .py(dp(6.))
                    .font_family(fonts.code.clone())
                    .typeset(density.terminal)
                    .text_color(colors.text)
                    .child(screen)
                    .children(ended.map(|ended| {
                        let under_output = shown_rows.is_some_and(|rows| rows > 0);
                        div()
                            .flex_none()
                            .when(under_output, |line| {
                                line.mt(dp(10.))
                                    .pt(dp(10.))
                                    .border_t_1()
                                    .border_color(colors.border_subtle)
                            })
                            .font_family(fonts.ui.clone())
                            .typeset(density.small)
                            .text_color(colors.text_faint)
                            .child(ended)
                    })),
            )
    }
}

impl TabItem for TerminalView {
    fn label(&self, cx: &App) -> SharedString {
        self.title(cx)
    }

    fn icon(&self) -> IconName {
        IconName::SquareTerminal
    }

    /// Ends the shell once the time to undo passes.
    fn closed(&mut self, cx: &mut Context<Self>) {
        let terminal = self.terminal.clone();
        Terminals::global(cx).update(cx, |terminals, cx| terminals.close(&terminal, cx));
    }

    fn focus(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus_handle.clone())
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
