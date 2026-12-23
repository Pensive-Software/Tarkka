use gpui::{div, prelude::*};
use theme::dp;

use super::FadeText;
use crate::gallery::Panel;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("fade_text", "gallery", || {
            let line = |text: &'static str| {
                let text = FadeText::new(text, |colors| colors.surface_panel);
                Panel::new(dp(200.), [div().px_2().child(text)]).into_any_element()
            };
            crate::Gallery::new("FadeText")
                .section(
                    "Fits or not",
                    [
                        ("Fits, no fade", line("feat: add the shell")),
                        (
                            "Too long, fades out",
                            line("feat: open the command palette with Ctrl K"),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 200.),
    ]
}
