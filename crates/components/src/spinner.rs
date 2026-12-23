//! A loader icon that turns while work runs, in place of the icon of the control that started it.

mod arc;

use std::time::Duration;

use gpui::{Animation, App, ElementId, Hsla, Transformation, Window, percentage, prelude::*, svg};
use theme::{ActiveTheme, Dp, IconSize};

use self::arc::{Arc, ease_out};
use crate::{Animate, IconName, icon::Size};

/// How long one turn takes.
const TURN: Duration = Duration::from_millis(900);
/// How long one that grows in takes to.
const GROW: Duration = Duration::from_millis(450);

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: Size,
    color: Option<Hsla>,
    grows_in: bool,
}

impl Spinner {
    /// A small spinner in `text_muted`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: Size::Density(IconSize::Small),
            color: None,
            grows_in: false,
        }
    }

    /// A size that follows the density.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = Size::Density(size);
        self
    }

    /// An exact size, for a spinner larger than any icon, such as one that fills a screen.
    pub fn exact_size(mut self, size: Dp) -> Self {
        self.size = Size::Exact(size);
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Starts as a dot that sweeps out into the arc, for one that shows up in empty space.
    pub fn grows_in(mut self) -> Self {
        self.grows_in = true;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.resolve(cx);
        let color = self.color.unwrap_or(cx.theme().colors.text_muted);
        if self.grows_in {
            let whole = Arc {
                grown: 1.,
                color,
                size,
            };
            let grow = Animation::new(GROW).with_easing(ease_out);
            return whole
                .animate(self.id, grow, |arc, grown| Arc { grown, ..arc })
                .into_any_element();
        }
        svg()
            .path(IconName::LoaderCircle.path())
            .size(size)
            .flex_none()
            .text_color(color)
            .animate(self.id, Animation::new(TURN).repeat(), |icon, delta| {
                icon.with_transformation(Transformation::rotate(percentage(delta)))
            })
            .into_any_element()
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
