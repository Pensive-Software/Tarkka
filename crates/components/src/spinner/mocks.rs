use std::time::Duration;

use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize};

use super::{
    GROW, Spinner, TURN,
    arc::{self, ease_out},
};

/// One that grows in, this many milliseconds after it showed up.
#[derive(IntoElement)]
struct Moment(f32);

impl RenderOnce for Moment {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let share = |of: Duration| self.0 / of.as_millis() as f32;
        let grown = ease_out(share(GROW));
        let color = cx.theme().colors.text_muted;
        div()
            .size(theme::dp(32.))
            .child(arc::still(share(TURN), grown, color))
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("spinner", "gallery", || {
            crate::Gallery::new("Spinner")
                .section(
                    "Sizes",
                    [
                        ("Small", Spinner::new("Small").size(IconSize::Small)),
                        ("Medium", Spinner::new("Medium").size(IconSize::Medium)),
                        ("Large", Spinner::new("Large").size(IconSize::Large)),
                        ("Exact 32", Spinner::new("Exact").exact_size(theme::dp(32.))),
                    ]
                    .map(|(label, spinner)| (label, spinner.into_any_element())),
                )
                .section(
                    "Growing in",
                    [0, 45, 90, 160, 270, 450]
                        .map(|ms| (format!("{ms} ms"), Moment(ms as f32).into_any_element())),
                )
                .into_any_element()
        })
        .size(600., 320.),
    ]
}
