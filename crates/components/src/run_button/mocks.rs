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
        ("tarkka", "cargo run", "Project"),
        (
            "demo",
            "cargo run -p tarkka --features demo -- --size 1280x800",
            "Project",
        ),
        ("mocks", "cargo mocks", "Project"),
        ("trace", "RUST_LOG=debug cargo run", "Local"),
    ]
    .map(|(name, command, section)| RunChoice {
        name: name.into(),
        command: command.into(),
        section: section.into(),
    })
    .into()
}

/// The picker open on more choices than it has room for, narrowed to those with `typed` in them.
fn long(id: &'static str, typed: &'static str) -> AnyElement {
    let scripts = (1..=20).map(|n| RunChoice {
        name: format!("task-{n}").into(),
        command: "node task.js".into(),
        section: "package.json, with npm".into(),
    });
    let choices = choices().into_iter().chain(scripts).collect();
    let field = div().w(dp(310.)).px_2().child(match typed {
        "" => "Find a configuration",
        typed => typed,
    });
    bar(
        id,
        RunButton::new(choices, Some(0))
            .opened(Some(Opened::highlighting(None)))
            .find(field, typed),
    )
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
                .section(
                    "Picker open, with demo hovered",
                    [(
                        "",
                        // Room for the picker, which hangs under the button.
                        div()
                            .h(dp(264.))
                            .child(bar(
                                "picker",
                                RunButton::new(choices(), Some(0))
                                    .opened(Some(Opened::highlighting(Some(1)))),
                            ))
                            .into_any_element(),
                    )],
                )
                .section(
                    "A long list",
                    [
                        ("", div().h(dp(580.)).child(long("long", ""))),
                        ("", div().h(dp(260.)).child(long("narrowed", "task-2"))),
                        ("", div().h(dp(160.)).child(long("nothing", "deploy"))),
                    ]
                    .map(|(label, picker)| (label, picker.into_any_element())),
                )
                .into_any_element()
        })
        .size(800., 2280.),
    ]
}
