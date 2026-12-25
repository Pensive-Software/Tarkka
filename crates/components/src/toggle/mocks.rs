use gpui::prelude::*;

use super::Toggle;

impl Toggle {
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("toggle", "gallery", || {
            crate::Gallery::new("Toggle")
                .section(
                    "States",
                    [
                        ("On", true, false),
                        ("Off", false, false),
                        ("On, hovered", true, true),
                        ("Off, hovered", false, true),
                    ]
                    .map(|(label, on, hovered)| {
                        (
                            label,
                            Toggle::new(label, on).hovered(hovered).into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(480., 200.),
    ]
}
