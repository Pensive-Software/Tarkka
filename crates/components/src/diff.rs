//! One line of a diff, and the colors each kind of line has.

use gpui::{
    AnyElement, App, Bounds, Div, Hsla, Pixels, TransformationMatrix, Window, canvas, div, point,
    prelude::*, size,
};
use theme::{ActiveTheme, Dp, IconSize, ThemeColors, dp};

use crate::{BlameMark, Icon, IconName};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// One of a conflict's markers, left behind without the rest of them.
    Marker,
}

impl LineKind {
    /// The meaning hue of every line but an unchanged one.
    pub fn hue(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added),
            LineKind::Removed => Some(colors.diff_removed),
            LineKind::Marker => Some(colors.diff_modified),
            LineKind::Context => None,
        }
    }

    /// The fill behind every line but an unchanged one.
    pub fn line_fill(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added_line),
            LineKind::Removed => Some(colors.diff_removed_line),
            LineKind::Marker => Some(colors.conflict_fill),
            LineKind::Context => None,
        }
    }

    /// The fill behind the changed words of an added or removed line.
    pub fn word_fill(self, colors: &ThemeColors) -> Option<Hsla> {
        match self {
            LineKind::Added => Some(colors.diff_added_word),
            LineKind::Removed => Some(colors.diff_removed_word),
            LineKind::Marker | LineKind::Context => None,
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
        column.w(NUMBER).pr_2()
    }
}

/// The bar between a row's number and its content, in the hue of what the row means.
pub(crate) fn edge_bar(hue: Option<Hsla>) -> Div {
    div()
        .flex_none()
        .w(BAR)
        .when_some(hue, |bar, hue| bar.bg(hue))
}

/// One line of a diff around content the caller draws: its new-file number, an edge bar in the
/// hue of its kind, and a faint fill unless it's unchanged. It's one code line tall, or as
/// many as its content wraps onto.
#[derive(IntoElement)]
pub struct DiffRow {
    kind: LineKind,
    number: Option<usize>,
    narrow: bool,
    marks: bool,
    caret: bool,
    current: bool,
    picked: Option<Picked>,
    commentable: bool,
    blame: Option<BlameMark>,
    content: AnyElement,
}

/// The number column's width, the edge bar's and the room before the content, in a row that isn't
/// narrow.
const NUMBER: Dp = dp(44.);
const BAR: Dp = dp(2.);
const LEAD: Dp = dp(12.);

impl DiffRow {
    /// Where a row's content starts, from its left edge.
    pub const CONTENT_START: Dp = dp(NUMBER.0 + BAR.0 + LEAD.0);

    pub fn new(kind: LineKind, number: Option<usize>, content: impl IntoElement) -> Self {
        Self {
            kind,
            number,
            narrow: false,
            marks: false,
            caret: false,
            current: false,
            picked: None,
            commentable: false,
            blame: None,
            content: content.into_any_element(),
        }
    }

    /// A slimmer number column and less room before the content, for a row that's one of
    /// several panes side by side.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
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

    /// A bright bar down the row's left edge, for the lines of the change being read.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// An accent bar down the row's left edge, and a fill over the lines someone picked.
    pub fn picked(mut self, picked: Option<Picked>) -> Self {
        self.picked = picked;
        self
    }

    /// Shows a plus over the number while the pointer is on the row, for a page that comments on
    /// the lines whose numbers are clicked.
    pub fn commentable(mut self) -> Self {
        self.commentable = true;
        self
    }

    /// Says before the number who last changed the line, where every row makes room for that.
    pub fn blame(mut self, blame: Option<BlameMark>) -> Self {
        self.blame = blame;
        self
    }
}

/// How a row that a comment would go on is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Only at its edge, for the line that's next until someone picks others.
    Next,
    /// Filled, for lines someone picked or is writing on.
    Lines,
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
        let line_height = density.code.height_of_lines(1, window);
        let marks = self.marks.then(|| {
            let rem = window.rem_size();
            let marks = continuation_marks(
                colors.text_disabled,
                density.code.line_spacing(window),
                density.icon_sm.to_pixels(rem),
            );
            div().flex_1().child(marks)
        });
        let number = self.number;
        let filled = self.picked == Some(Picked::Lines);
        // A band would cover the fill.
        let blame = self.blame.map(|blame| match filled {
            true => blame.banded(false),
            false => blame,
        });
        let banded = blame.as_ref().is_some_and(|blame| blame.banded);
        // Where the row's own marks start, clear of the strip and picture that blame has.
        let edge = match blame.is_some() {
            true => BlameMark::WIDTH,
            false => dp(0.),
        };
        div()
            .relative()
            .flex()
            .w_full()
            .min_h(line_height)
            .when(self.caret, |row| {
                row.debug_selector(move || format!("caret-line:{}", number.unwrap_or_default()))
            })
            .children(blame)
            .child(
                number_column(self.narrow)
                    .when(banded, |column| column.bg(colors.surface_band))
                    .flex()
                    .flex_col()
                    .text_color(hue.unwrap_or(colors.text_disabled))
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
                    .when_else(self.narrow, |code| code.pl(dp(10.)), |code| code.pl(LEAD))
                    .overflow_hidden()
                    .when_some(fill, |code, fill| code.bg(fill))
                    .child(self.content),
            )
            .when(self.current, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(edge)
                        .top_0()
                        .bottom_0()
                        .w(dp(3.))
                        .bg(colors.text_strong),
                )
            })
            .when(filled, |row| row.bg(colors.accent_tint_hover))
            .when(self.picked.is_some(), |row| {
                row.child(
                    div()
                        .absolute()
                        .left(edge)
                        .top_0()
                        .bottom_0()
                        .w_1()
                        .bg(colors.accent_solid),
                )
            })
            .when(self.commentable, |row| {
                row.group("line").child(
                    div()
                        .absolute()
                        .left(edge + dp(8.))
                        .top(dp(2.))
                        .size(dp(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(density.radius_sm)
                        .bg(colors.accent_solid)
                        .invisible()
                        .group_hover("line", |plus| plus.visible())
                        .child(
                            Icon::new(IconName::Plus)
                                .size(IconSize::Small)
                                .color(colors.accent_label),
                        ),
                )
            })
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::{Sample, mocks};
