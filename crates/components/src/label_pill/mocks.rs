use gpui::prelude::*;
use theme::program_color;

use super::LabelPill;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("label_pill", "gallery", || {
            let pill = |name: &'static str, [red, green, blue]: [u8; 3]| {
                let pill = LabelPill::new(name, program_color(red, green, blue));
                (name, pill.into_any_element())
            };
            crate::Gallery::new("LabelPill")
                .section(
                    "Colors",
                    [
                        pill("Breaks kiosks", [198, 62, 48]),
                        pill("Quick win", [28, 140, 84]),
                        pill("From a harbor", [18, 126, 150]),
                        pill("Design", [124, 80, 214]),
                        pill("Pale", [222, 236, 178]),
                        pill("Black", [0, 0, 0]),
                    ],
                )
                .into_any_element()
        })
        .size(800., 180.),
    ]
}
