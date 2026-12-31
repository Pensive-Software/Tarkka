//! A person's profile picture. While the picture loads, and for someone who has none, the avatar is a
//! round pattern worked out from their name, so the same person always gets the same pattern.

use std::sync::Arc;

use gpui::{
    App, Bounds, Global, Hsla, Pixels, RenderImage, SharedString, Window, canvas, div, fill, img,
    point, prelude::*, size,
};
use theme::{ActiveTheme, Dp, ThemeColors, dp};

/// How many cells the pattern has on each side.
const CELLS: usize = 5;

/// Finds a person's picture by their login. Every [`Avatar`] calls this function each time the avatar is
/// drawn. A function that returns `None` because the picture is still loading has to have the window
/// drawn again once the picture has loaded.
#[derive(Clone, Copy)]
pub struct Pictures(pub fn(&SharedString, &mut App) -> Option<Arc<RenderImage>>);

impl Global for Pictures {}

#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    /// Who `Pictures` is asked for.
    login: Option<SharedString>,
    size: Dp,
}

impl Avatar {
    pub(crate) const SIZE: Dp = dp(20.);

    /// 20 px across, in every density.
    pub fn new(name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self {
            login: Some(name.clone()),
            name,
            size: Self::SIZE,
        }
    }

    /// For someone named otherwise than where their picture is. Without a `login` they have none.
    pub fn login(mut self, login: Option<SharedString>) -> Self {
        self.login = login;
        self
    }

    /// 16 px across, for a menu's rows.
    pub fn small(mut self) -> Self {
        self.size = dp(16.);
        self
    }
}

/// A hash of `name` that's the same on every machine and run (FNV-1a).
fn hash(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

fn color(hash: u32, colors: &ThemeColors) -> Hsla {
    let hues = [
        colors.ansi_red,
        colors.ansi_green,
        colors.ansi_yellow,
        colors.ansi_blue,
        colors.ansi_magenta,
        colors.ansi_cyan,
        colors.syntax.number,
    ];
    hues[hash as usize % hues.len()]
}

/// Whether the pattern fills the cell at `row` and `column`. Its right half mirrors its left.
fn filled(hash: u32, row: usize, column: usize) -> bool {
    let column = column.min(CELLS - 1 - column);
    hash >> (8 + row * CELLS.div_ceil(2) + column) & 1 == 1
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pictures = cx.try_global::<Pictures>().copied();
        let picture =
            (pictures.zip(self.login)).and_then(|(Pictures(find), login)| find(&login, cx));
        let colors = &cx.theme().colors;
        let hash = hash(&self.name);
        let color = color(hash, colors);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .rounded_full()
            .bg(colors.control_outline)
            .child(match picture {
                Some(picture) => img(picture)
                    .size(self.size)
                    .rounded_full()
                    .into_any_element(),
                None => pattern(hash, color)
                    .size(self.size / 8. * CELLS as f32)
                    .into_any_element(),
            })
    }
}

/// Paints the cells in one element, since a long list draws a picture on every row.
fn pattern(hash: u32, color: Hsla) -> impl Styled + IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            // A cell runs to the next one's edge on the screen's own pixels, which leaves no
            // seams between them.
            let scale = window.scale_factor();
            let edge = |start: Pixels, index: usize| {
                let along = bounds.size.width * (index as f32 / CELLS as f32);
                ((start + along) * scale).round() / scale
            };
            for row in 0..CELLS {
                for column in (0..CELLS).filter(|&column| filled(hash, row, column)) {
                    let (left, top) = (edge(bounds.left(), column), edge(bounds.top(), row));
                    let right = edge(bounds.left(), column + 1);
                    let bottom = edge(bounds.top(), row + 1);
                    let cell = Bounds::new(point(left, top), size(right - left, bottom - top));
                    window.paint_quad(fill(cell, color));
                }
            }
        },
    )
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
