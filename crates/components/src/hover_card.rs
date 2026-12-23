//! A raised box under the pointer that says what's under it: the problems there, then what a
//! language server says about the symbol.

use std::rc::Rc;

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use markdown::Document;
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Shadow, Typeset, dp};

use crate::{CodeLook, MarkdownText, Tone, child_id};

/// Wide enough for most signatures on one line.
const MAX_WIDTH: Dp = dp(560.);
/// Longer documentation scrolls.
const MAX_HEIGHT: Dp = dp(360.);

const PADDING_X: Dp = dp(10.);

#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    problems: Vec<(Tone, SharedString, Option<SharedString>)>,
    docs: Option<(Rc<Document>, Rc<[CodeLook]>)>,
}

impl HoverCard {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            problems: Vec::new(),
            docs: None,
        }
    }

    /// A problem at the pointer, with what reported it, such as `rustc`.
    pub fn problem(
        mut self,
        tone: Tone,
        message: impl Into<SharedString>,
        source: Option<SharedString>,
    ) -> Self {
        self.problems.push((tone, message.into(), source));
        self
    }

    /// What's said about the symbol, with how its code looks.
    pub fn docs(mut self, docs: Rc<Document>, look: Rc<[CodeLook]>) -> Self {
        self.docs = (!docs.blocks.is_empty()).then_some((docs, look));
        self
    }

    /// Whether it has anything to show.
    pub fn is_empty(&self) -> bool {
        self.problems.is_empty() && self.docs.is_none()
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let divider = !self.problems.is_empty() && self.docs.is_some();
        let lines = |text: &SharedString| {
            text.split('\n')
                .map(|line| div().child(SharedString::from(line.to_owned())))
                .collect::<Vec<_>>()
        };
        let problems = self.problems.into_iter().map(|(tone, message, source)| {
            div()
                .flex()
                .items_start()
                .gap_1p5()
                .children(tone.icon(IconSize::Small, colors).map(|icon| {
                    // Centered on the first line of the message.
                    div()
                        .flex()
                        .items_center()
                        .h(density.small.line_height)
                        .child(icon)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(colors.text_strong)
                        .children(lines(&message)),
                )
                .children(source.map(|source| div().text_color(colors.text_faint).child(source)))
        });
        let docs = self.docs.map(|(docs, look)| {
            let around = (PADDING_X * 2.).to_pixels(window.rem_size()) + HAIRLINE * 2.;
            let width = MAX_WIDTH.to_pixels(window.rem_size()) - around;
            MarkdownText::new(child_id(&self.id, "docs"), docs, width)
                .look(look)
                .small()
        });
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .gap_2()
            .max_w(MAX_WIDTH)
            .max_h(MAX_HEIGHT)
            .overflow_y_scroll()
            .px(PADDING_X)
            .py_2()
            .rounded(density.radius_md)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_raised)
            .shadow(Shadow::Small.layers(cx))
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .whitespace_normal()
            // The editor under it doesn't take the pointer's clicks or scrolling.
            .occlude()
            .children(problems)
            .children(divider.then(|| div().h(HAIRLINE).bg(colors.border_subtle)))
            .children(docs)
    }
}

#[cfg(feature = "mocks")]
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
