//! The highlight on the selected row of a narrow list, which slides to the next one.

use std::time::Duration;

use gpui::{Animation, App, Div, Empty, Window, div, ease_out_quint, prelude::*};
use theme::{ActiveTheme, Dp, dp};

use super::ListRow;
use crate::Animate;

/// How long the highlight takes to reach another row.
const SLIDE: Duration = Duration::from_millis(150);

/// Where the highlight is: a row counted from the top of the list, which is between two rows
/// where the list has moved under it, and how many levels in it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowPlace {
    pub row: f32,
    pub depth: usize,
}

/// The fill behind the selected row, or the bright length of the guide it's on. It's placed from the
/// top of a list whose rows are [`ListRow::narrow`] and [`ListRow::without_fill`].
#[derive(IntoElement)]
pub struct ListRowHighlight {
    at: RowPlace,
    from: Option<(RowPlace, usize)>,
    part: Part,
}

/// The highlight's fill goes under the rows, and its length of guide over them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Fill,
    Guide,
}

impl ListRowHighlight {
    /// The fill, which goes before the rows.
    pub fn fill(at: RowPlace) -> Self {
        Self {
            at,
            from: None,
            part: Part::Fill,
        }
    }

    /// The bright length of guide, which goes after them.
    pub fn guide(at: RowPlace) -> Self {
        Self {
            part: Part::Guide,
            ..Self::fill(at)
        }
    }

    /// Slides from another place, on the `move`th time it moved.
    pub fn from(mut self, from: Option<(RowPlace, usize)>) -> Self {
        self.from = from;
        self
    }
}

impl RenderOnce for ListRowHighlight {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let height = density.row_height;
        let part = self.part;
        // The outermost rows are on no guide.
        if part == Part::Guide && self.at.depth == 0 {
            return Empty.into_any_element();
        }
        let corner = |place: RowPlace| {
            let left = ListRow::innermost_guide(place.depth, density);
            (left, height * place.row)
        };
        let to = corner(self.at);
        let element = match part {
            Part::Fill => div()
                .left_0()
                .right_0()
                .rounded(density.radius_md)
                .bg(colors.surface_selected),
            Part::Guide => div().w(dp(2.)).bg(colors.text_strong),
        }
        .absolute()
        .h(height);
        let place = move |element: Div, (left, top): (Dp, Dp)| match part {
            Part::Fill => element.top(top),
            Part::Guide => element.top(top).left(left),
        };
        let from = self.from.map(|(from, moves)| (corner(from), moves));
        match from.filter(|(from, _)| *from != to) {
            Some((from, moves)) => {
                let name = match part {
                    Part::Fill => "row-fill",
                    Part::Guide => "row-guide",
                };
                element
                    .animate(
                        (name, moves),
                        Animation::new(SLIDE).with_easing(ease_out_quint()),
                        move |element, delta| {
                            let along = |from: Dp, to: Dp| from + (to - from) * delta;
                            place(element, (along(from.0, to.0), along(from.1, to.1)))
                        },
                    )
                    .into_any_element()
            }
            None => place(element, to).into_any_element(),
        }
    }
}
