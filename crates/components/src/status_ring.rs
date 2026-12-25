//! A ring in a status color that fills to show how much of something is done, such as staged or
//! settled.

use gpui::{App, ElementId, Window, div, prelude::*};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, ColorRole, Dp, dp};

use crate::{Callback, Icon, IconName, OnClick as _, callback};

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum RingFill {
    Empty,
    /// Some of it, such as a few of the uncommitted files.
    Half,
    /// All of it, with nothing left to choose, such as a file in a commit.
    Full,
    /// All of it, once someone staged or settled it. Its row goes quiet with `ListRow::muted`.
    Checked,
}

#[derive(IntoElement)]
pub struct StatusRing {
    id: ElementId,
    fill: RingFill,
    color: ColorRole,
    size: Dp,
    locked: bool,
    on_click: Option<Callback<()>>,
}

impl StatusRing {
    /// A 12 px ring with a 2 px stroke in `text_muted`.
    pub fn new(id: impl Into<ElementId>, fill: RingFill) -> Self {
        Self {
            id: id.into(),
            fill,
            color: |colors| colors.text_muted,
            size: dp(12.),
            locked: false,
            on_click: None,
        }
    }

    /// Picks the color role, such as `|colors| colors.diff_added`.
    pub fn color(mut self, color: ColorRole) -> Self {
        self.color = color;
        self
    }

    pub fn size(mut self, size: Dp) -> Self {
        self.size = size;
        self
    }

    /// Fades a full one and takes no clicks, for what has to stay staged.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for StatusRing {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click.filter(|_| !self.locked);
        let colors = &cx.theme().colors;
        let color = match self.locked {
            true => theme::faded((self.color)(colors), 0.5),
            false => (self.color)(colors),
        };
        let stroke = dp(2.);
        let inner = self.size - stroke * 2.;
        div()
            .debug_selector(|| format!("ring:{}", self.id))
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .size(self.size)
            .rounded_full()
            // See-through, the stroke would show over the fill.
            .when(!self.locked, |ring| ring.border(stroke).border_color(color))
            .map(|ring| match self.fill {
                RingFill::Empty => ring,
                // As tall as the ring's inside, since a height of its own rounds separately and
                // can fall a pixel short of the stroke.
                RingFill::Half => {
                    ring.child(div().w(inner / 2.).h_full().rounded_l(inner / 2.).bg(color))
                }
                RingFill::Full => ring.bg(color),
                RingFill::Checked => ring.justify_center().bg(color).child(
                    Icon::new(IconName::CheckHeavy)
                        .exact_size(inner)
                        .color(colors.surface_panel),
                ),
            })
            .when(on_click.is_some(), |ring| ring.cursor_pointer())
            .on_click_callback(on_click)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
