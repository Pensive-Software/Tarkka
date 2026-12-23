use std::rc::Rc;

use gpui::prelude::*;
use markdown::Document;

use super::HoverCard;
use crate::Tone;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("hover_card", "gallery", || {
            const GREET: &str = "```rust\npub fn greet(name: &str) -> String\n```\n\nGreets `name`, shortened to fit the **limit**. See [`Limits`](https://example.com).";
            const LIMITS: &str = "```rust\nsmoke\n```\n\n---\n\n```rust\npub struct Limits {\n    pub chars: usize,\n}\n```\n\nHow long things may be.\n\n- `chars`: characters, not bytes";
            let docs = |card: HoverCard, text| card.docs(Document::docs(text).into(), Rc::default());
            let card = |id: &'static str| HoverCard::new(id);
            crate::Gallery::new("Hover card")
                .section(
                    "Problems",
                    [
                        (
                            "Error",
                            card("error")
                                .problem(
                                    Tone::Error,
                                    "cannot find value `nme` in this scope",
                                    Some("rustc".into()),
                                )
                                .into_any_element(),
                        ),
                        (
                            "Warning and a note",
                            card("warning")
                                .problem(
                                    Tone::Warning,
                                    "not yet implemented",
                                    Some("clippy".into()),
                                )
                                .problem(Tone::Neutral, "expected due to this", None)
                                .into_any_element(),
                        ),
                    ],
                )
                .section(
                    "Symbols",
                    [
                        (
                            "Signature and docs",
                            docs(card("docs"), GREET).into_any_element(),
                        ),
                        (
                            "Sections",
                            docs(card("sections"), LIMITS).into_any_element(),
                        ),
                    ],
                )
                .section(
                    "Both",
                    [(
                        "A problem on a symbol",
                        docs(card("both")
                            .problem(
                                Tone::Error,
                                "mismatched types
expected `u8`, found `&str`",
                                Some("rustc".into()),
                            ), GREET)
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(820., 720.),
    ]
}
