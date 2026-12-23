use gpui::prelude::*;

use super::Activity;
use crate::Tone;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("activity", "gallery", || {
            crate::Gallery::new("Activity")
                .section(
                    "Progress",
                    [
                        ("Just started", Activity::progress("start", 0.08)),
                        ("Most of the way", Activity::progress("most", 0.62)),
                        ("Size unknown, a sweep", Activity::unknown("sweep")),
                    ]
                    .map(|(label, activity)| (label, activity.into_any_element())),
                )
                .section(
                    "Labeled, and how it went",
                    [
                        ("Running", Activity::unknown("running").label("Cloning zed")),
                        (
                            "Succeeded",
                            Activity::unknown("succeeded")
                                .label("Cloned zed")
                                .outcome(Tone::Success),
                        ),
                        (
                            "Failed",
                            Activity::unknown("failed")
                                .label("Couldn't clone")
                                .outcome(Tone::Error),
                        ),
                    ]
                    .map(|(label, activity)| (label, activity.into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 320.),
    ]
}
