//! The spinner's arc, drawn as a path so it can grow, where the icon only comes whole.

use std::f32::consts::{PI, TAU};

use gpui::{
    Animation, App, Bounds, FillOptions, Hsla, PathBuilder, PathStyle, Pixels, Point, Window,
    canvas, div, point, prelude::*,
};
use theme::Dp;

use super::TURN;
use crate::Animate;

/// The icon's own proportions, of a side of 24.
const RADIUS: f32 = 9. / 24.;
const STROKE: f32 = 2. / 24.;
/// How far round the whole arc goes.
const SWEEP: f32 = TAU * 0.8;

/// How far from round its edge may be, in pixels. The default leaves corners that show at this size.
const TOLERANCE: f32 = 0.01;

/// The arc grown to `grown` of its length, turning.
#[derive(IntoElement)]
pub(super) struct Arc {
    pub grown: f32,
    pub color: Hsla,
    pub size: Dp,
}

impl RenderOnce for Arc {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Self { grown, color, size } = self;
        div().size(size).flex_none().animate(
            "turn",
            Animation::new(TURN).repeat(),
            move |arc, turn| arc.child(still(turn, grown, color)),
        )
    }
}

/// The arc a `turn` of the way round.
pub(super) fn still(turn: f32, grown: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint(bounds, turn * TAU, SWEEP * grown, color, window),
    )
    .size_full()
}

/// Paints an arc with round ends, `sweep` long from the angle `tail`. With no length it's a dot.
fn paint(bounds: Bounds<Pixels>, tail: f32, sweep: f32, color: Hsla, window: &mut Window) {
    let side = bounds.size.width;
    let (radius, half) = (side * RADIUS, side * STROKE / 2.);
    let (inner, outer) = (radius - half, radius + half);
    let at = |angle: f32, radius: Pixels| -> Point<Pixels> {
        bounds.center() + point(radius * angle.cos(), radius * angle.sin())
    };
    let head = tail + sweep;
    let long = sweep > PI;
    let round = |radius: Pixels| point(radius, radius);
    let smooth = FillOptions::default().with_tolerance(TOLERANCE);
    let mut path = PathBuilder::fill().with_style(PathStyle::Fill(smooth));
    path.move_to(at(tail, outer));
    path.arc_to(round(outer), Pixels::ZERO, long, true, at(head, outer));
    path.arc_to(round(half), Pixels::ZERO, false, true, at(head, inner));
    path.arc_to(round(inner), Pixels::ZERO, long, false, at(tail, inner));
    path.arc_to(round(half), Pixels::ZERO, false, true, at(tail, outer));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// How quickly the arc grows: most of the way at once, then easing into its whole length.
pub(super) fn ease_out(delta: f32) -> f32 {
    1. - (1. - delta).powi(3)
}
