use std::time::Duration;

use gpui::prelude::*;

use super::Toast;
use crate::{Tag, Tone};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("toast", "gallery", || {
            crate::Gallery::new("Toast")
                .section(
                    "Tones",
                    [
                        (
                            "Error, half its time left",
                            Toast::new("error", Tone::Error, "Couldn't read changes")
                                .tag(Tag::new("Fixture").accent())
                                .detail(
                                    "~/code/harbor-wt/tooltip-clip is not in a sample repository",
                                )
                                .copies("Couldn't read changes")
                                .timer(Duration::from_secs(20), Duration::from_secs(11), None)
                                .into_any_element(),
                        ),
                        (
                            "Warning",
                            Toast::new(
                                "warning",
                                Tone::Warning,
                                "#418 was dropped from the merge queue",
                            )
                            .tag(Tag::new("GitHub"))
                            .detail("It or one under it was closed")
                            .copies("#418 was dropped from the merge queue")
                            .timer(Duration::from_secs(20), Duration::from_secs(15), None)
                            .into_any_element(),
                        ),
                        (
                            "Neutral, with an action",
                            Toast::new("action", Tone::Neutral, "Closed cargo test")
                                .counting_note("Its shell stops in 8 seconds")
                                .action("Undo", |_, _| {})
                                .timer(Duration::from_secs(20), Duration::from_secs(12), None)
                                .into_any_element(),
                        ),
                        (
                            "Working",
                            Toast::new("working", Tone::Neutral, "Pushing")
                                .working(true)
                                .tag(Tag::new("Git"))
                                .note("2 commits to origin/feat/command-palette")
                                .into_any_element(),
                        ),
                        (
                            "Success",
                            Toast::new("success", Tone::Success, "Cloned harbor")
                                .tag(Tag::new("Git"))
                                .detail("~/code/harbor")
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(960., 480.),
    ]
}
