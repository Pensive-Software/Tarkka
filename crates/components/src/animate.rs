//! Things that move over time, timed by the executor's clock, which a test moves, rather than the
//! real clock GPUI's `with_animation` reads.

use std::{panic::Location, time::Duration};

use gpui::{
    Animation, AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window,
};
use web_time::Instant;

/// Animates an element as GPUI's `with_animation` does, with the same durations and easing, but
/// reads the time from `cx.background_executor().now()`. A test moves that clock itself, so it
/// draws the same frames on every run. With motion reduced, a one-shot animation draws its
/// end and a repeating one its start, unless it
/// [ignores reduced motion](Animated::ignoring_reduced_motion).
pub trait Animate: IntoElement + Sized + 'static {
    /// Draws the element through `animator` with the eased progress of `animation`, which starts
    /// the first frame an element with `id` draws, unless it [starts at](Animated::starting_at)
    /// a time of its own. Only the duration, easing and whether it repeats are read.
    fn animate(
        self,
        id: impl Into<ElementId>,
        animation: Animation,
        animator: impl Fn(Self, f32) -> Self + 'static,
    ) -> Animated<Self> {
        debug_assert!(
            !animation.synced && animation.max_fps.is_none(),
            "Animate doesn't sync animations or limit their frame rate"
        );
        Animated {
            id: id.into(),
            element: Some(self),
            animation,
            animator: Box::new(animator),
            start: None,
            ignores_reduced_motion: false,
        }
    }
}

impl<E: IntoElement + 'static> Animate for E {}

/// An element drawn through an animation, which [`Animate::animate`] makes.
pub struct Animated<E> {
    id: ElementId,
    element: Option<E>,
    animation: Animation,
    animator: Box<dyn Fn(E, f32) -> E>,
    start: Option<Instant>,
    ignores_reduced_motion: bool,
}

impl<E> Animated<E> {
    /// Starts the animation at `start`, a time from the executor's clock, rather than the first
    /// frame it draws, for one that began before it was drawn, such as time running out.
    pub fn starting_at(mut self, start: Instant) -> Self {
        self.start = Some(start);
        self
    }

    /// Keeps moving with motion reduced, for an animation that shows something, such as how much
    /// time is left, rather than one that only eases a change.
    pub fn ignoring_reduced_motion(mut self) -> Self {
        self.ignores_reduced_motion = true;
        self
    }
}

impl<E: IntoElement + 'static> IntoElement for Animated<E> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<E: IntoElement + 'static> Element for Animated<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let now = cx.background_executor().now();
        let start = self.start.unwrap_or_else(|| {
            let global_id = global_id.expect("an animation has an id");
            window.with_element_state(global_id, |start, _| {
                let start = start.unwrap_or(now);
                (start, start)
            })
        });
        let (progress, done) = progress(
            &self.animation,
            now.duration_since(start),
            cx.reduce_motion() && !self.ignores_reduced_motion,
        );
        if !done {
            #[expect(
                clippy::disallowed_methods,
                reason = "this is the frame loop Animate's callers go through"
            )]
            window.request_animation_frame();
        }
        let element = self.element.take().expect("an element draws once");
        let value = (self.animation.easing)(progress);
        let mut element = (self.animator)(element, value).into_any_element();
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// Calls `step` with the executor's time once each frame is drawn, until it returns false, for
/// something that moves outside any element, such as a scroll.
pub fn each_frame(
    window: &Window,
    mut step: impl FnMut(Instant, &mut Window, &mut App) -> bool + 'static,
) {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the frame loop each_frame callers go through"
    )]
    window.on_next_frame(move |window, cx| {
        if step(cx.background_executor().now(), window, cx) {
            each_frame(window, step);
        }
    });
}

/// How far through `animation` it is once `elapsed` has passed, before easing, and whether it has
/// stopped moving.
fn progress(animation: &Animation, elapsed: Duration, reduce_motion: bool) -> (f32, bool) {
    let duration = animation.duration;
    let repeats = !animation.oneshot;
    if reduce_motion || duration.is_zero() {
        return (if repeats { 0. } else { 1. }, true);
    }
    if repeats {
        // Takes the remainder before converting, as an f32 of a long run's seconds is too coarse.
        let into_turn = elapsed.as_nanos() % duration.as_nanos();
        return (into_turn as f32 / duration.as_nanos() as f32, false);
    }
    let through = elapsed.as_secs_f32() / duration.as_secs_f32();
    (through.min(1.), through >= 1.)
}

#[cfg(test)]
mod tests;
