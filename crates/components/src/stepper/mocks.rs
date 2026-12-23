use gpui::prelude::*;

use super::Stepper;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("stepper", "gallery", || {
            crate::Gallery::new("Stepper")
                .section(
                    "Range",
                    [
                        ("Within", "100%", true, true),
                        ("At the start", "80%", false, true),
                        ("At the end", "200%", true, false),
                    ]
                    .map(|(label, value, can_decrease, can_increase)| {
                        (
                            label,
                            Stepper::new(label, value)
                                .limits(can_decrease, can_increase)
                                .into_any_element(),
                        )
                    }),
                )
                .section(
                    "Values",
                    [
                        ("Zoom", "110%"),
                        ("Code size", "14 px"),
                        ("Toast", "3 seconds"),
                    ]
                    .map(|(label, value)| (label, Stepper::new(label, value).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
