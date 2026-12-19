//! Hands the mouse wheel to a control with ordered values once the pointer has rested on it, so
//! scrolling past a card never changes a value but resting on one lets the wheel step through it.

use std::{rc::Rc, time::Duration};

use gpui::{AnyElement, App, ElementId, ScrollEvent, Task, Window, deferred, div, prelude::*};
use theme::{Dp, IconSize, dp};

use crate::{Callback, Icon, IconName, Tooltip, child_id};

/// How long the pointer rests on a control before it takes the wheel.
const DWELL: Duration = Duration::from_millis(400);
/// How far a trackpad scrolls for one step. A wheel steps once per notch.
const TRACKPAD_STEP: Dp = dp(24.);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    /// The pointer arrived, and the wheel still scrolls the page. Counts arrivals, to ignore a
    /// timer from an earlier one.
    Resting(usize),
    Armed,
}

struct WheelState {
    phase: Phase,
    arrivals: usize,
    /// Scroll not yet turned into a step, in steps.
    pending: f32,
    _arm: Option<Task<()>>,
}

#[derive(IntoElement)]
pub struct ScrollToChange {
    id: ElementId,
    control: AnyElement,
    armed: Option<bool>,
    on_step: Option<Callback<isize>>,
}

impl ScrollToChange {
    pub fn new(id: impl Into<ElementId>, control: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            control: control.into_any_element(),
            armed: None,
            on_step: None,
        }
    }

    /// Shows the hint that the control is armed, for a mock. Resting on it does the same.
    pub fn armed(mut self, armed: bool) -> Self {
        self.armed = Some(armed);
        self
    }

    /// Called with 1 for each step down the wheel, or right, and -1 for each step up.
    pub fn on_step(mut self, handler: impl Fn(isize, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ScrollToChange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(child_id(&self.id, "wheel"), cx, |_, _| WheelState {
            phase: Phase::Idle,
            arrivals: 0,
            pending: 0.,
            _arm: None,
        });
        let phase = match self.armed {
            Some(true) => Phase::Armed,
            Some(false) => Phase::Idle,
            None => state.read(cx).phase,
        };
        let hint = (phase == Phase::Armed).then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_full()
                .mr_2()
                .flex()
                .items_center()
                .child(
                    deferred(Tooltip::new(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(Icon::new(IconName::ChevronsUpDown).size(IconSize::Small))
                            .child("Scroll to change"),
                    ))
                    .priority(1),
                )
        });
        let on_step = self.on_step;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .child(self.control)
            .children(hint)
            .on_hover({
                let state = state.clone();
                move |hovered, _, cx| {
                    let hovered = *hovered;
                    state.update(cx, |state, cx| {
                        state.pending = 0.;
                        state._arm = None;
                        if !hovered {
                            state.phase = Phase::Idle;
                            cx.notify();
                            return;
                        }
                        state.arrivals += 1;
                        let arrival = state.arrivals;
                        state.phase = Phase::Resting(arrival);
                        state._arm = Some(cx.spawn(async move |state, cx| {
                            cx.background_executor().timer(DWELL).await;
                            state
                                .update(cx, |state, cx| {
                                    if state.phase == Phase::Resting(arrival) {
                                        state.phase = Phase::Armed;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        }));
                        cx.notify();
                    })
                }
            })
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                if state.read(cx).phase != Phase::Armed {
                    return;
                }
                cx.stop_propagation();
                let per_step = TRACKPAD_STEP.to_pixels(window.rem_size());
                // A wheel reports lines, one per notch, and a trackpad reports pixels.
                let steps = match event.delta {
                    gpui::ScrollDelta::Lines(lines) => -lines.y,
                    gpui::ScrollDelta::Pixels(pixels) => -(pixels.y / per_step),
                };
                let whole = state.update(cx, |state, _| {
                    state.pending += steps;
                    let whole = state.pending.trunc();
                    state.pending -= whole;
                    whole as isize
                });
                if whole != 0
                    && let Some(handler) = &on_step
                {
                    handler(whole.signum(), window, cx)
                }
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("scroll_to_change", "gallery", || {
            let control =
                || crate::SegmentedControl::new("line-numbers", ["Off", "New file", "Both"], 1);
            crate::Gallery::new("ScrollToChange")
                .section(
                    "States",
                    [("Resting or away", false), ("Armed", true)].map(|(label, armed)| {
                        (
                            label,
                            div()
                                .pl(dp(150.))
                                .child(ScrollToChange::new(label, control()).armed(armed))
                                .into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(960., 200.),
    ]
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests point and scroll at window pixels"
)]
mod tests;
