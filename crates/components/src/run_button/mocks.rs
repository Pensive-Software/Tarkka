use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::{RunButton, RunChoice, RunState};
use crate::{Opened, TitleBar, Tone};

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

pub(crate) fn mocks() -> Vec<mock::Mock> {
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
