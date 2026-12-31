use gpui::prelude::*;

use super::IconButton;
use crate::{IconName, Tone};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("icon_button", "gallery", || {
            crate::Gallery::new("IconButton")
                .section(
                    "Icons",
                    [
                        ("Fetch", IconName::RefreshCw),
                        ("Settings", IconName::Settings),
                        ("Minimize", IconName::WindowMinimize),
                        ("Maximize", IconName::WindowMaximize),
                        ("Close", IconName::WindowClose),
                    ]
                    .map(|(label, icon)| (label, IconButton::new(label, icon).into_any_element())),
                )
                .section(
                    "Turns something on and off",
                    [("Off", false), ("On", true)].map(|(label, on)| {
                        let button = IconButton::new(label, IconName::History).on(on);
                        (label, button.into_any_element())
                    }),
                )
                .section(
                    "Busy",
                    [(
                        "Fetching",
                        IconButton::new("fetching", IconName::RefreshCw)
                            .busy(true)
                            .into_any_element(),
                    )],
                )
                .section(
                    "Outcomes",
                    [
                        ("Fetched", Tone::Success),
                        ("Couldn't fetch", Tone::Error),
                        ("A hint", Tone::Warning),
                    ]
                    .map(|(label, tone)| {
                        let button = IconButton::new(label, IconName::RefreshCw).outcome(tone);
                        (label, button.into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(640., 450.),
    ]
}
