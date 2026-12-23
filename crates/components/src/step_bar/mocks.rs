use gpui::{AnyElement, prelude::*};

use super::{Step, StepBar};

fn bar(id: &'static str, back: bool, next: &'static str, on: bool, help: bool) -> AnyElement {
    let back = Step::new("Back", Some("Shift Space".into())).enabled(back);
    let next = Step::new(next, on.then(|| "Space".into())).enabled(on);
    StepBar::new(id, back, next, "4 of 23")
        .help_open(help)
        .into_any_element()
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
                .into_any_element()
        })
        .size(1160., 340.),
    ]
}
