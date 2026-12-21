//! A diff line around content the caller draws: its new-file number, an edge bar and a fill,
//! running down every row when the content wraps.

#[cfg(feature = "mocks")]
use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Div, Hsla, Pixels, TransformationMatrix, Window, canvas, div, point,
    prelude::*, size,
};
use theme::{ActiveTheme, ThemeColors, dp};

use crate::IconName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// On one side of a conflict.
    Conflict,
}

impl LineKind {
    /// The meaning hue of every line but an unchanged one.
    pub fn hue(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added),
            LineKind::Removed => Some(colors.diff_removed),
            LineKind::Conflict => Some(colors.diff_modified),
            LineKind::Context => None,
        }
    }

    /// The fill behind an added or removed line.
    pub fn line_fill(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added_line),
            LineKind::Removed => Some(colors.diff_removed_line),
            LineKind::Context | LineKind::Conflict => None,
        }
    }

    /// The fill behind the changed words of an added or removed line.
    pub fn word_fill(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added_word),
            LineKind::Removed => Some(colors.diff_removed_word),
            LineKind::Context | LineKind::Conflict => None,
        }
    }
}

/// The column a row's line number goes in, or a slimmer one for a row that shares the width
/// with others beside it.
pub(crate) fn number_column(narrow: bool) -> Div {
    let column = div().flex_none().text_right();
    if narrow {
        column.w(dp(30.)).pr(dp(6.))
    } else {
        column.w(dp(44.)).pr_2()
    }
}

/// The bar between a row's number and its content, in the hue of what the row means.
pub(crate) fn edge_bar(hue: Option<Hsla>) -> Div {
    div()
        .flex_none()
        .w(dp(2.))
        .when_some(hue, |bar, hue| bar.bg(hue))
}

/// One line of a diff around content the caller draws: its new-file number, an edge bar in the
/// hue of its kind, and a faint fill when it's added or removed. It's one code line tall, or as
/// many as its content wraps onto.
#[derive(IntoElement)]
pub struct DiffRow {
    kind: LineKind,
    number: Option<usize>,
    narrow: bool,
    grow: bool,
    marks: bool,
    caret: bool,
    content: AnyElement,
}

impl DiffRow {
    pub fn new(kind: LineKind, number: Option<usize>, content: impl IntoElement) -> Self {
        Self {
            kind,
            number,
            narrow: false,
            grow: false,
            marks: false,
            caret: false,
            content: content.into_any_element(),
        }
    }

    /// A slimmer number column and less room before the content, for a row that's one of
    /// several panes side by side.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// Takes the height left in the column it's in, with its bar and fill running down it.
    pub fn grow(mut self, grow: bool) -> Self {
        self.grow = grow;
        self
    }

    /// Marks each row after the first in the number column, for content that wraps.
    pub fn marks(mut self, marks: bool) -> Self {
        self.marks = marks;
        self
    }

    /// Whether the caret is on this row, which tests find as `caret-line:{number}`.
    pub fn caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }
}

/// A mark beside every code line of the space it's given, for the rows a wrapped line continues
/// on.
fn continuation_marks(color: Hsla, line_height: Pixels, icon: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let rows = (bounds.size.height / line_height).round() as usize;
            for row in 0..rows {
                let top = bounds.top() + line_height * row as f32 + (line_height - icon) / 2.;
                let mark = Bounds::new(point(bounds.right() - icon, top), size(icon, icon));
                window
                    .paint_svg(
                        mark,
                        IconName::CornerDownRight.path(),
                        None,
                        TransformationMatrix::unit(),
                        color,
                        cx,
                    )
                    .ok();
            }
        },
    )
    .size_full()
}

impl RenderOnce for DiffRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let (hue, fill) = (self.kind.hue(colors), self.kind.line_fill(colors));
        let line_height = density.code.line_height;
        let marks = self.marks.then(|| {
            let rem = window.rem_size();
            let marks = continuation_marks(
                colors.text_disabled,
                line_height.to_pixels(rem),
                density.icon_sm.to_pixels(rem),
            );
            div().flex_1().child(marks)
        });
        let number = self.number;
        div()
            .flex()
            .w_full()
            .min_h(line_height)
            .when(self.caret, |row| {
                row.debug_selector(move || format!("caret-line:{}", number.unwrap_or_default()))
            })
            .when(self.grow, |row| row.flex_1())
            .child(
                number_column(self.narrow)
                    .flex()
                    .flex_col()
                    .text_color(hue.unwrap_or(colors.diff_line_number))
                    .child(
                        div()
                            .h(line_height)
                            .children(self.number.map(|number| number.to_string())),
                    )
                    .children(marks),
            )
            .child(edge_bar(hue))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_else(self.narrow, |code| code.pl(dp(10.)), |code| code.pl_3())
                    .overflow_hidden()
                    .when_some(fill, |code, fill| code.bg(fill))
                    .child(self.content),
            )
    }
}

/// A row of plain text with one range of changed words, for the gallery.
#[cfg(feature = "mocks")]
#[derive(IntoElement)]
pub(crate) struct Sample(
    pub(crate) LineKind,
    pub(crate) Option<usize>,
    pub(crate) &'static str,
    pub(crate) Option<Range<usize>>,
);

#[cfg(feature = "mocks")]
impl RenderOnce for Sample {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        use theme::Typeset as _;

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

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("diff", "gallery", || {
            crate::Gallery::new("Diff row")
                .section(
                    "Every kind of line",
                    [(
                        "Context, added, and a removed line paired with the one that replaced it",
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
                            ])
                            .into_any_element(),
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
        .size(800., 460.),
    ]
}
