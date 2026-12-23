use gpui::{AnyElement, SharedString, div, prelude::*};
use theme::dp;

use super::{TerminalButton, TerminalChoice};
use crate::{Opened, RunButton, TitleBar};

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

pub(crate) fn mocks() -> Vec<mock::Mock> {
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
                .section(
                    "Menu open",
                    [
                        (
                            "The shown one hovered",
                            dp(180.),
                            TerminalButton::new(branch(), terminals(true))
                                .opened(Some(Opened::highlighting(Some(0)))),
                        ),
                        (
                            "No terminals yet",
                            dp(90.),
                            TerminalButton::new(branch(), Vec::new())
                                .opened(Some(Opened::highlighting(None))),
                        ),
                    ]
                    // `room` for the menu, which hangs under the button.
                    .map(|(label, room, terminal)| {
                        let open = div().h(room).child(bar(label, terminal));
                        (label, open.into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(800., 780.),
    ]
}
