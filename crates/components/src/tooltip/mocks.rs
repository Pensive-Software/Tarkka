use gpui::prelude::*;

use super::Tooltip;
use crate::{Tag, Tone};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("tooltip", "gallery", || {
            crate::Gallery::new("Tooltip")
                .section(
                    "Kinds",
                    [
                        ("Text", Tooltip::new("Fetch from origin").into_any_element()),
                        (
                            "With a shortcut",
                            Tooltip::new("docs/design.md")
                                .shortcut("Copy", "Ctrl Shift C")
                                .into_any_element(),
                        ),
                    ],
                )
                .section(
                    "Tones",
                    [
                        (Tone::Success, "Copied path"),
                        (Tone::Warning, "Push isn't wired up yet"),
                        (Tone::Error, "Fetch failed"),
                    ]
                    .map(|(tone, text)| {
                        (
                            format!("{tone:?}"),
                            Tooltip::new(text).tone(tone).into_any_element(),
                        )
                    }),
                )
                .section(
                    "Notices",
                    [
                        (
                            "With a tag",
                            Tooltip::new("Push isn't wired up yet")
                                .tone(Tone::Warning)
                                .tag(Tag::new("UI"))
                                .into_any_element(),
                        ),
                        (
                            "With a detail",
                            Tooltip::new("Fetch failed")
                                .tone(Tone::Error)
                                .tag(Tag::new("Fixture").accent())
                                .detail("FakeGit has no remote for ~/Projects/tarkka")
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 420.),
    ]
}
