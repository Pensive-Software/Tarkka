use gpui::{AnyElement, App, Window, div, prelude::*};
use theme::{Dp, dp};

use super::{Step, StepBar};

fn bar(id: &'static str, back: bool, next: &'static str, on: bool, help: bool) -> AnyElement {
    let back = Step::new("Back", Some("Shift Space".into())).enabled(back);
    let next = Step::new(next, on.then(|| "Space".into())).enabled(on);
    StepBar::new(id, back, next, "4 of 23")
        .help_open(help)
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
            .room(Some(self.0.to_pixels(window.rem_size())));
        div().flex().w(self.0).child(bar)
    }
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
        .size(1160., 480.),
    ]
}
