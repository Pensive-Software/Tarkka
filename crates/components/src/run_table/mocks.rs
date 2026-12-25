use gpui::{AnyElement, div, point, prelude::*, px};
use theme::dp;

use super::{Arrival, RunField, RunRow, RunTable};
use crate::{Button, ButtonStyle, IconName, Kbd, SegmentedControl};

impl RunTable {
    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }
}

/// The gallery's arriving copy, held still over the row it lands on.
#[expect(
    clippy::disallowed_methods,
    reason = "an arrival is placed in window pixels, as a table measures its rows"
)]
fn parked() -> Arrival {
    Arrival {
        id: "arrival".into(),
        from: point(px(32.), px(1580.)),
        to: point(px(32.), px(1580.)),
        width: px(620.),
    }
}

fn saved(name: &'static str, command: &'static str) -> RunRow {
    RunRow::Saved {
        name: name.into(),
        command: command.into(),
    }
}

fn project() -> Vec<RunRow> {
    vec![
        saved("tarkka", "cargo run"),
        saved(
            "demo",
            "cargo run -p tarkka --features demo -- --size 1280x800",
        ),
        saved("mocks", "cargo mocks"),
    ]
}

fn open(name: &'static str, command: &'static str, below: AnyElement) -> RunRow {
    let field = |text: &'static str, focused| RunField {
        input: div().child(text).into_any_element(),
        focused,
        refused: false,
    };
    RunRow::Open {
        name: field(name, false),
        command: field(command, true),
        below,
    }
}

fn table(table: RunTable) -> AnyElement {
    div().w(dp(620.)).child(table).into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("run_table", "gallery", || {
            let editing = || {
                let switch = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_1p5()
                    .child("For")
                    .child(
                        SegmentedControl::new("for", ["Everyone", "Only you"], Some(0)).compact(),
                    );
                let buttons = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(switch)
                    .child(div().flex_1())
                    .child(
                        Button::new("delete", "Delete")
                            .style(ButtonStyle::Secondary)
                            .small(),
                    )
                    .child(
                        Button::new("cancel", "Cancel")
                            .style(ButtonStyle::Secondary)
                            .small(),
                    )
                    .child(
                        Button::new("save", "Save")
                            .style(ButtonStyle::Primary)
                            .small(),
                    );
                let mut rows = project();
                rows[1] = open(
                    "demo",
                    "cargo run -p tarkka --features demo -- --size 1280x800",
                    buttons.into_any_element(),
                );
                rows.push(RunRow::Draft);
                rows
            };
            let adding = || {
                let hint = div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(Kbd::new("Enter"))
                    .child("adds it")
                    .child(div().w(dp(8.)))
                    .child(Kbd::new("Esc"))
                    .child("clears it");
                let mut rows = vec![saved("docs", "mdbook serve docs")];
                rows.push(open(
                    "trace",
                    "RUST_LOG=debug cargo run",
                    hint.into_any_element(),
                ));
                rows
            };
            let untrusted = || {
                let mut rows = project();
                rows.push(RunRow::Note {
                    icon: IconName::ShieldOff,
                    text: "tarkka isn't trusted, so these can't be changed".into(),
                    action: Button::new("trust", "Trust tarkka…")
                        .style(ButtonStyle::Secondary)
                        .small()
                        .into_any_element(),
                });
                rows
            };
            let mut reading = project();
            reading.push(RunRow::Draft);
            crate::Gallery::new("RunTable")
                .section(
                    "Editable",
                    [
                        (
                            "With demo hovered",
                            table(
                                RunTable::new("reading", reading)
                                    .editable(true)
                                    .hovered(Some(1)),
                            ),
                        ),
                        (
                            "Editing demo",
                            table(RunTable::new("editing", editing()).editable(true)),
                        ),
                        (
                            "Adding one",
                            table(RunTable::new("adding", adding()).editable(true)),
                        ),
                    ],
                )
                .section(
                    "Read-only",
                    [
                        ("", table(RunTable::new("read-only", project()))),
                        (
                            "Not trusted",
                            table(RunTable::new("untrusted", untrusted())),
                        ),
                    ],
                )
                .section(
                    "Moved here",
                    [(
                        "mocks sliding up into its row from another table",
                        table(RunTable::new("arriving", project()).arriving(2, Some(parked()))),
                    )],
                )
                .into_any_element()
        })
        .size(800., 1720.),
    ]
}
