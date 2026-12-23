//! The highlight on the file being read, which slides to the next one.

use std::time::Duration;

use gpui::{Animation, App, Div, Window, div, ease_out_quint, prelude::*};
use theme::{ActiveTheme, Density, Dp, dp};

use super::guide;
use crate::Animate;

/// How long the highlight takes to reach another file.
const SLIDE: Duration = Duration::from_millis(150);

/// Where the highlight is: a row counted from the top of the list, which is between two rows
/// where the list has moved under it, and how many levels in it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavPlace {
    pub row: f32,
    pub depth: usize,
}

/// The fill behind the current row and the bright length of guide beside it, for a list whose
/// top is its own.
#[derive(IntoElement)]
pub struct FileNavHighlight {
    at: NavPlace,
    from: Option<(NavPlace, usize)>,
    part: Part,
}

/// The highlight's fill goes under the rows, and its length of guide over them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Fill,
    Guide,
}

/// The shape of every fill behind a row, in from the list's edges.
pub(super) fn row_fill(density: &Density) -> Div {
    div()
        .absolute()
        .left_1()
        .right_1p5()
        .rounded(density.radius_md)
}

impl FileNavHighlight {
    /// The fill, which goes before the rows.
    pub fn fill(at: NavPlace) -> Self {
        Self {
            at,
            from: None,
            part: Part::Fill,
        }
    }

    /// The bright length of guide, which goes after them.
    pub fn guide(at: NavPlace) -> Self {
        Self {
            part: Part::Guide,
            ..Self::fill(at)
        }
    }

    /// Slides from another place, on the `move`th time it moved.
    pub fn from(mut self, from: Option<(NavPlace, usize)>) -> Self {
        self.from = from;
        self
    }
}

impl RenderOnce for FileNavHighlight {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let height = density.row_height;
        let to = self.at;
        let left = move |place: NavPlace| guide(place.depth);
        let top = move |place: NavPlace| height * place.row;
        let part = self.part;
        let element = match part {
            Part::Fill => row_fill(density).bg(colors.surface_selected),
            Part::Guide => div().absolute().w(dp(2.)).bg(colors.text_strong),
        }
        .when(part == Part::Guide, |guide| {
            guide.debug_selector(|| "nav-guide".into())
        })
        .h(height);
        let place = move |element: Div, y: Dp, x: Dp| match part {
            Part::Fill => element.top(y),
            Part::Guide => element.top(y).left(x),
        };
        match self.from.filter(|(from, _)| *from != to) {
            Some((from, moves)) => {
                let name = match part {
                    Part::Fill => "nav-fill",
                    Part::Guide => "nav-guide",
                };
                element
                    .animate(
                        (name, moves),
                        Animation::new(SLIDE).with_easing(ease_out_quint()),
                        move |element, delta| {
                            place(
                                element,
                                top(from) + (top(to) - top(from)) * delta,
                                left(from) + (left(to) - left(from)) * delta,
                            )
                        },
                    )
                    .into_any_element()
            }
            None => place(element, top(to), left(to)).into_any_element(),
        }
    }
}
