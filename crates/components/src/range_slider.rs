//! A slider with a thumb at each end of a range, under bars that show how much there is at each
//! step. A press moves the nearest thumb there, and dragging goes on with that thumb.

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, Context, DragMoveEvent, ElementId, Empty, MouseButton, MouseDownEvent, Pixels,
    Window, canvas, div, prelude::*, relative,
};
use theme::{ActiveTheme, Dp, dp};

use crate::{Callback, child_id};

const BARS: Dp = dp(38.);
const THUMB: Dp = dp(14.);
const LINE: Dp = dp(2.);

/// Which end of the range a press took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Thumb {
    From,
    To,
}

/// The range `from..to`, counted in steps.
type Steps = (usize, usize);

#[derive(IntoElement)]
pub struct RangeSlider {
    id: ElementId,
    bars: Vec<usize>,
    range: Steps,
    on_change: Option<Callback<Steps>>,
}

/// The slider a drag started on.
#[derive(Clone)]
struct Dragged(ElementId);

impl Render for Dragged {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl RangeSlider {
    /// One step for each of `bars`, whose heights compare to the tallest, with the range starting
    /// before the step at `from` and ending before the one at `to`.
    pub fn new(id: impl Into<ElementId>, bars: Vec<usize>, (from, to): (usize, usize)) -> Self {
        Self {
            id: id.into(),
            bars,
            range: (from, to),
            on_change: None,
        }
    }

    /// Called with the new range, which always holds at least a step.
    pub fn on_change(
        mut self,
        handler: impl Fn((usize, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// The boundary between steps nearest to `x`.
fn step_at(x: Pixels, track: Bounds<Pixels>, steps: usize) -> usize {
    let along = ((x - track.left()) / track.size.width).clamp(0., 1.);
    (along * steps as f32).round() as usize
}

fn nearest(step: usize, (from, to): Steps) -> Thumb {
    if step.abs_diff(from) <= step.abs_diff(to) {
        Thumb::From
    } else {
        Thumb::To
    }
}

/// The range once `thumb` moves to `step`, stopping a step short of the other thumb.
fn moved(thumb: Thumb, step: usize, (from, to): Steps) -> Steps {
    match thumb {
        Thumb::From => (step.min(to - 1), to),
        Thumb::To => (from, step.max(from + 1)),
    }
}

impl RenderOnce for RangeSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(child_id(&self.id, "held"), cx, |_, _| Thumb::From);
        let colors = &cx.theme().colors;
        let radius = cx.density().radius_sm / 2.;
        let (steps, range) = (self.bars.len(), self.range);
        let tallest = self.bars.iter().copied().max().unwrap_or(0).max(1);
        let along = |step: usize| relative(step as f32 / steps as f32);
        let track = Rc::new(Cell::new(Bounds::default()));

        let bars = self.bars.iter().enumerate().map(|(step, &count)| {
            let bar = if (range.0..range.1).contains(&step) {
                colors.text_faint
            } else {
                colors.border
            };
            // One that isn't empty always shows.
            let least = if count > 0 { LINE } else { dp(0.) };
            div()
                .flex_1()
                .h(relative(count as f32 / tallest as f32))
                .min_h(least)
                .rounded_t(radius)
                .bg(bar)
        });
        let line = || div().absolute().top_0().h(LINE);
        let thumb = |step: usize| {
            div()
                .absolute()
                .top(-THUMB / 2. + LINE / 2.)
                .left(along(step))
                .ml(-THUMB / 2.)
                .size(THUMB)
                .rounded_full()
                .border_2()
                .border_color(colors.surface_raised)
                .bg(colors.text_strong)
        };
        let id = self.id.clone();
        div()
            .debug_selector(|| format!("slider:{}", self.id))
            .id(self.id.clone())
            .relative()
            .pb(THUMB / 2.)
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_0p5()
                    .h(BARS)
                    .children(bars)
                    .child({
                        let track = track.clone();
                        canvas(move |bounds, _, _| track.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .inset_0()
                    }),
            )
            .child(
                div()
                    .relative()
                    .h(LINE)
                    .child(line().w_full().bg(colors.border))
                    .child(
                        line()
                            .left(along(range.0))
                            .w(along(range.1 - range.0))
                            .bg(colors.text_strong),
                    )
                    .child(thumb(range.0))
                    .child(thumb(range.1)),
            )
            .when_some(self.on_change, |slider, on_change| {
                let dragging = on_change.clone();
                let taken = held.clone();
                slider
                    .on_mouse_down(
                        MouseButton::Left,
                        move |event: &MouseDownEvent, window, cx| {
                            let step = step_at(event.position.x, track.get(), steps);
                            let thumb = nearest(step, range);
                            taken.update(cx, |held, _| *held = thumb);
                            let to = moved(thumb, step, range);
                            if to != range {
                                on_change(to, window, cx);
                            }
                        },
                    )
                    .on_drag(Dragged(self.id), |dragged, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| dragged.clone())
                    })
                    .on_drag_move(move |event: &DragMoveEvent<Dragged>, window, cx| {
                        if event.drag(cx).0 != id {
                            return;
                        }
                        let step = step_at(event.event.position.x, event.bounds, steps);
                        let to = moved(*held.read(cx), step, range);
                        if to != range {
                            dragging(to, window, cx);
                        }
                    })
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("range_slider", "gallery", || {
            let slider = |bars: &[usize], range| {
                div()
                    .w(dp(200.))
                    .p_2p5()
                    .child(RangeSlider::new("slider", bars.to_vec(), range))
                    .into_any_element()
            };
            const MANY: &[usize] = &[11, 13, 19, 28, 42, 23, 25, 17, 6, 4];
            const FEW: &[usize] = &[0, 0, 1, 0, 0, 0, 0, 1, 1, 1];
            crate::Gallery::new("RangeSlider")
                .section(
                    "Ranges",
                    [
                        ("Everything", slider(MANY, (0, 10))),
                        ("Part of it", slider(MANY, (3, 6))),
                        ("One step", slider(MANY, (4, 5))),
                        ("Little to show", slider(FEW, (0, 10))),
                    ],
                )
                .into_any_element()
        })
        .size(960., 230.),
    ]
}

#[cfg(test)]
mod tests;
