use std::ops::Range;

use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset as _, dp};

use super::{DiffRow, LineKind, Picked};

/// A row of plain text with one range of changed words, for the gallery.
#[derive(IntoElement)]
pub(crate) struct Sample(
    pub(crate) LineKind,
    pub(crate) Option<usize>,
    pub(crate) &'static str,
    pub(crate) Option<Range<usize>>,
);

impl RenderOnce for Sample {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Sample(kind, number, text, changed) = self;
        let theme = cx.theme();
        let word = gpui::HighlightStyle {
            background_color: kind.word_fill(&theme.colors),
            ..Default::default()
        };
        let text = gpui::StyledText::new(text).with_highlights(changed.map(|range| (range, word)));
        div()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(theme.colors.text)
            // Only rows that wrap show a mark.
            .child(DiffRow::new(kind, number, text).marks(true))
    }
}

/// Lines of a change with two of them picked, in the code font.
#[derive(IntoElement)]
struct PickedSample;

impl RenderOnce for PickedSample {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let row = |number, text: &'static str, picked| {
            DiffRow::new(LineKind::Added, Some(number), text)
                .current(true)
                .picked(picked)
        };
        let theme = cx.theme();
        div()
            .w(dp(640.))
            .whitespace_nowrap()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(theme.colors.text)
            .child(row(24, "let id = field(\"id\")?;", Some(Picked::Next)))
            .child(row(25, "let pier = field(\"pier\")?;", Some(Picked::Lines)))
            .child(row(
                26,
                "let leaves = field(\"leaves\")?;",
                Some(Picked::Lines),
            ))
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("diff", "gallery", || {
            crate::Gallery::new("Diff row")
                .section(
                    "Every kind of line",
                    [(
                        "Context, added, a removed line paired with the one that replaced it, and a \
                         marker left behind by a conflict",
                        div()
                            .w(dp(640.))
                            .py_1()
                            .whitespace_nowrap()
                            .children([
                                Sample(
                                    LineKind::Context,
                                    Some(21),
                                    "        let theme = cx.theme();",
                                    None,
                                ),
                                Sample(
                                    LineKind::Added,
                                    Some(22),
                                    "        let density = cx.density();",
                                    None,
                                ),
                                Sample(LineKind::Context, Some(23), "        h_flex()", None),
                                Sample(
                                    LineKind::Removed,
                                    None,
                                    "            .h(px(28.))",
                                    Some(15..22),
                                ),
                                Sample(
                                    LineKind::Added,
                                    Some(24),
                                    "            .h(density.row_height)",
                                    Some(15..33),
                                ),
                                Sample(
                                    LineKind::Context,
                                    Some(25),
                                    "            .gap(density.row_gap)",
                                    None,
                                ),
                                Sample(LineKind::Marker, Some(26), ">>>>>>> work-setup", None),
                            ])
                            .into_any_element(),
                    )],
                )
                .section(
                    "On a page that takes comments",
                    [(
                        "The line a comment would go on, and two that are picked",
                        PickedSample.into_any_element(),
                    )],
                )
                .section(
                    "Content that wraps",
                    [(
                        "Its bar and fill run down every row, and the gutter can mark the rows \
                         after the first",
                        div()
                            .w(dp(360.))
                            .py_1()
                            .child(Sample(
                                LineKind::Added,
                                Some(24),
                                "let height = density.code.line_height * rows as f32;",
                                Some(13..50),
                            ))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(800., 600.),
    ]
}
