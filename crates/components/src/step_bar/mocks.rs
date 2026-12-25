use gpui::{AnyElement, App, Window, div, prelude::*};
use theme::{Dp, dp};

use super::{Step, StepBar};

fn bar(id: &'static str, back: bool, next: &'static str, on: bool, help: bool) -> AnyElement {
    let back = Step::new("Back", Some("Shift Space".into())).enabled(back);
    let next = Step::new(next, on.then(|| "Space".into())).enabled(on);
    StepBar::new(id, back, next, "4 of 23")
        .help_open(help)
        .on_help(|_, _| {})
        .into_any_element()
}

/// The bar of the conflict screen, which has no list of keys.
fn settling(id: &'static str, next: Step, typing: bool) -> AnyElement {
    let back = Step::new("Back", Some("Shift Space".into()));
    StepBar::new(id, back, next, "2 of 4")
        .typing(typing)
        .into_any_element()
}

/// A bar with only so much room.
#[derive(IntoElement)]
struct Within(Dp);

impl RenderOnce for Within {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let back = Step::new("Back", Some("Shift Space".into()));
        let next = Step::new("Next change", Some("Space".into())).short("Next");
        let bar = StepBar::new("within", back, next, "4 of 23")
            .short_count("4/23")
            .on_help(|_, _| {})
            .room(Some(self.0.to_pixels(window.rem_size())));
        div().flex().w(self.0).child(bar)
    }
}

fn next_file() -> Step {
    Step::new("Next file", Some("Space".into()))
}

fn commit() -> Step {
    Step::new("Commit merge", Some("Ctrl Enter".into())).works_while_typing(true)
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("step_bar", "gallery", || {
            crate::Gallery::new("StepBar")
                .section(
                    "Steps",
                    [
                        (
                            "At the start",
                            bar("start", false, "Next change", true, false),
                        ),
                        ("Partway", bar("partway", true, "Next change", true, false)),
                        (
                            "In a change taller than the page",
                            bar("long", true, "118 more lines", true, false),
                        ),
                        ("At the end", bar("end", true, "Last change", false, false)),
                        (
                            "With the keys open",
                            bar("help", true, "Next change", true, true),
                        ),
                    ],
                )
                .section(
                    "Ready for the next step",
                    [
                        ("Ready", settling("ready", next_file().ready(true), false)),
                        (
                            "While typing",
                            settling("typing", next_file().ready(true), true),
                        ),
                        (
                            "While typing, with keys that still work",
                            settling("commit", commit().ready(true), true),
                        ),
                    ],
                )
                .section(
                    "Where there's little room",
                    [
                        ("360", Within(dp(360.)).into_any_element()),
                        ("280", Within(dp(280.)).into_any_element()),
                        ("190", Within(dp(190.)).into_any_element()),
                        ("130", Within(dp(130.)).into_any_element()),
                    ],
                )
                .into_any_element()
        })
        .size(1160., 660.),
    ]
}
