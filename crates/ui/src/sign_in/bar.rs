//! The bar over a step's terminal: what it's for, how it went and the way back.

use components::{Button, ButtonStyle, CopyButton, Icon, IconName, Tone};
use gpui::{App, Div, Entity, Stateful, div, prelude::*};
use model::{Terminal, TerminalStatus};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{Ask, SignIn, Step};

impl SignIn {
    /// `None` when `terminal` isn't the last step's. `again` starts its command over. It scrolls once
    /// it's taller than the room there is.
    pub fn bar(
        &self,
        terminal: &Entity<Terminal>,
        again: Button,
        narrow: bool,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        let step = self.step_in(terminal)?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let status = terminal.read(cx).status();
        let worked = matches!(status, TerminalStatus::Exited(exit) if exit.success());
        let running = terminal.read(cx).is_running();
        let says = match step {
            Step::Install(_) if running => "Installing the GitHub CLI for pull requests",
            Step::Install(_) if worked => "The GitHub CLI is installed",
            Step::Install(_) => "The GitHub CLI isn't installed yet",
            Step::Update(_) if running => "Updating the GitHub CLI for pull requests",
            Step::Update(_) if worked => "The GitHub CLI is updated",
            Step::Update(_) => "The GitHub CLI isn't updated yet",
            Step::SignIn(_) if running => "Signing in for pull requests",
            Step::SignIn(_) if worked => "You're signed in",
            Step::SignIn(_) => "You aren't signed in yet",
        };
        let icon = match (running, worked) {
            (true, _) => None,
            (false, true) => Tone::Success.icon(IconSize::Medium, colors),
            (false, false) => Tone::Error.icon(IconSize::Medium, colors),
        };
        let icon = icon.unwrap_or_else(|| {
            Icon::new(IconName::GitPullRequest)
                .size(IconSize::Medium)
                .color(colors.text_muted)
        });
        let next = Step::SignIn(self.ways.command);
        let installed = worked && matches!(step, Step::Install(_));
        let next = installed.then(|| {
            let run = Button::new("next-step", "Run in terminal")
                .icon(IconName::SquareTerminal)
                .style(ButtonStyle::Outline)
                .small()
                .narrow(narrow)
                .on_click(self.asks(Ask::Run(next)));
            let command = div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .font_family(theme.fonts.code.clone())
                        .text_color(colors.text_muted)
                        .child(next.command()),
                )
                .child(CopyButton::new("copy-next", next.command()).with_tooltip());
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap_2()
                .when(!narrow, |next| next.child(command))
                .child(run)
        });
        let failed = !running && !worked;
        let back = match narrow {
            true => "Back",
            false => "Back to pull requests",
        };
        let back = Button::new("back-to-pull-requests", back)
            .style(match failed || installed {
                true => ButtonStyle::Quiet,
                false => ButtonStyle::Outline,
            })
            .small()
            .narrow(narrow)
            .on_click(self.asks(Ask::GoBack));
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .gap_y_1()
            .min_h(density.row_height + dp(8.))
            .py_1()
            .pl_3()
            .pr_2()
            .border_b_1()
            .border_color(colors.border_subtle)
            .typeset(density.small)
            .child(
                div()
                    .flex()
                    .flex_grow(1.)
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .when(!narrow, |said| said.child(div().flex_none().child(icon)))
                    .child(div().min_w_0().text_color(colors.text_strong).child(says)),
            )
            .children(next)
            .children(failed.then(|| again.narrow(narrow)))
            .child(back);
        let scrolls = div().id("sign-in-bar").min_h_0().overflow_y_scroll();
        Some(scrolls.child(bar))
    }
}
