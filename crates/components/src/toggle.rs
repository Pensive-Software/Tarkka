//! An on/off switch. The outline stays the same either way. When on, the knob slides across and
//! lights up, and a fill as tall as the knob grows behind it.

use std::{rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt, App, ClickEvent, ElementId, Window, div, ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, Dp, dp};

use crate::{
    Callback,
    transition::{mix, transition},
};

const WIDTH: Dp = dp(34.);
const HEIGHT: Dp = dp(20.);
const KNOB: Dp = dp(16.);
/// Between the knob or fill and the outline, which takes the other pixel of the 2 px around them.
const INSET: Dp = dp(1.);
const SLIDE: Duration = Duration::from_millis(120);

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    hovered: bool,
    on_change: Option<Callback<bool>>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            hovered: false,
            on_change: None,
        }
    }

    /// Draws the outline as hovered, for a mock. The pointer does the same.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// Called with the new value when the switch is clicked.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let change = transition(&self.id, self.on, window, cx);
        let colors = &cx.theme().colors;
        let (off_knob, on_knob) = (colors.text_disabled, colors.text_strong);
        let hover_outline = colors.text_disabled;
        let left = |on: bool| if on { WIDTH - KNOB - INSET * 3. } else { INSET };
        // Ends where the knob ends, so while off it hides under the knob.
        let fill_width = |left: Dp| left + KNOB - INSET;
        let knob = div().absolute().top(INSET).size(KNOB).rounded_full();
        let fill = div()
            .absolute()
            .top(INSET)
            .left(INSET)
            .h(KNOB)
            .rounded_full()
            .bg(colors.text_disabled);
        let (knob, fill) = if change.moved() {
            let from = change.from;
            let slide = || Animation::new(SLIDE).with_easing(ease_out_quint());
            let toward = move |delta: f32| left(from) + (left(!from) - left(from)) * delta;
            let (start, end) = if from {
                (on_knob, off_knob)
            } else {
                (off_knob, on_knob)
            };
            (
                knob.with_animation(
                    change.animation_id(&self.id, "knob"),
                    slide(),
                    move |knob, delta| knob.left(toward(delta)).bg(mix(start, end, delta)),
                )
                .into_any_element(),
                fill.with_animation(
                    change.animation_id(&self.id, "fill"),
                    slide(),
                    move |fill, delta| fill.w(fill_width(toward(delta))),
                )
                .into_any_element(),
            )
        } else {
            (
                knob.left(left(self.on))
                    .bg(if self.on { on_knob } else { off_knob })
                    .into_any_element(),
                fill.w(fill_width(left(self.on))).into_any_element(),
            )
        };
        let on = self.on;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(WIDTH)
            .h(HEIGHT)
            .rounded_full()
            .border_1()
            .border_color(if self.hovered {
                hover_outline
            } else {
                colors.control_outline
            })
            .bg(colors.surface_app)
            .hover(|track| track.border_color(hover_outline))
            .child(fill)
            .child(knob)
            .when_some(self.on_change, |track, handler| {
                track.on_click(move |_: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    handler(!on, window, cx)
                })
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("toggle", "gallery", || {
            crate::Gallery::new("Toggle")
                .section(
                    "States",
                    [
                        ("On", true, false),
                        ("Off", false, false),
                        ("On, hovered", true, true),
                        ("Off, hovered", false, true),
                    ]
                    .map(|(label, on, hovered)| {
                        (
                            label,
                            Toggle::new(label, on).hovered(hovered).into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(480., 200.),
    ]
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests click and scroll at window pixels"
)]
mod tests;
