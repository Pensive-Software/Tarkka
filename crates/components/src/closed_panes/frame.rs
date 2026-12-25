//! The frame around a conflict: a line over and under it in each pane, and the bands that join
//! the sides to the result.

use std::{collections::HashMap, ops::Range};

use gpui::{
    AvailableSpace, Bounds, ElementId, Hsla, PathBuilder, Pixels, Window, canvas, div, point,
    prelude::*, size,
};
use theme::ActiveTheme;

use super::{Drawing, RESULT, exactly, layout::Layout, walk::Walk};
use crate::{
    Answer, ConflictEdge,
    answer_buttons::answer_fill,
    conflict_row::{current_mark, in_hue},
};

/// Where a conflict starts and ends in a pane.
type Ends = [Pixels; 2];

/// Frames the conflicts in view and marks the `current` one, and gives how tall the result is in
/// each.
pub(super) fn frame_conflicts(
    walks: &[Walk; 3],
    layout: &Layout,
    current: Option<usize>,
    drawing: &mut Drawing,
) -> HashMap<usize, Pixels> {
    let in_view = walks.each_ref().map(Walk::rows);
    let in_view = in_view
        .into_iter()
        .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
        .unwrap_or_default();
    let mut results = HashMap::new();
    for (at, conflict) in layout.conflicts.iter().enumerate() {
        let Range { start, end } = conflict.rows;
        if end <= in_view.start || start >= in_view.end {
            continue;
        }
        let ends = [0, 1, 2].map(|pane| [start, end].map(|row| layout.top(walks, pane, row)));
        let [top, bottom] = ends[RESULT];
        results.insert(at, bottom - top);
        for (pane, answer) in conflict.answers.into_iter().enumerate() {
            place_edges(at, pane, answer, ends[pane], layout, drawing);
        }
        for pane in [0, 2] {
            place_band(at, pane, conflict.answers[pane], ends, layout, drawing);
        }
        if current == Some(at) {
            let [top, bottom] = ends[0];
            let room = size(AvailableSpace::MinContent, (bottom - top).into());
            drawing.place(current_mark(drawing.cx), point(Pixels::ZERO, top), room);
        }
    }
    results
}

/// Places the lines over and under the conflict at `at` in `pane`, or only one where the two
/// would meet.
fn place_edges(
    at: usize,
    pane: usize,
    answer: Option<Answer>,
    [top, bottom]: Ends,
    layout: &Layout,
    drawing: &mut Drawing,
) {
    let edge = |part: &str| {
        let id = ElementId::Name(format!("{part}-{pane}-{at}").into());
        div().flex().w_full().child(ConflictEdge::new(id, answer))
    };
    let left = layout.starts[pane];
    let room = size(layout.widths[pane].into(), AvailableSpace::MinContent);
    drawing.place(edge("top"), point(left, top), room);
    if bottom - top > layout.edge {
        drawing.place(edge("bottom"), point(left, bottom - layout.edge), room);
    }
}

/// Places the band beside `pane`, a side, that joins the conflict at `at` there to the result.
fn place_band(
    at: usize,
    pane: usize,
    answer: Option<Answer>,
    ends: [Ends; 3],
    layout: &Layout,
    drawing: &mut Drawing,
) {
    let after = pane > RESULT;
    let left = match after {
        true => layout.starts[pane] - layout.band,
        false => layout.starts[pane] + layout.widths[pane],
    };
    // From the pane's own lines to the result, whichever way that is.
    let mut joined = [ends[pane], ends[RESULT]];
    if after {
        joined.reverse();
    }
    let joined = joined.map(|ends| ends.map(|y| drawing.origin.y + y));
    let fill = answer_fill(answer, &drawing.cx.theme().colors);
    let edge = layout.edge;
    let band = in_hue(
        ElementId::Name(format!("band-{pane}-{at}").into()),
        answer,
        move |band, hue| {
            let paint = move |bounds, (), window: &mut Window, _: &mut _| {
                paint_band(bounds, joined, edge, fill, hue, window);
            };
            band.size_full()
                .child(canvas(|_, _, _| {}, paint).size_full())
        },
        drawing.window,
        drawing.cx,
    );
    let room = exactly(layout.band, layout.line);
    drawing.place(band, point(left, Pixels::ZERO), room);
}

/// Paints a band across `bounds` between what it joins, filled in `fill` and edged in `hue`.
fn paint_band(
    bounds: Bounds<Pixels>,
    [[top, bottom], [to_top, to_bottom]]: [Ends; 2],
    edge: Pixels,
    fill: Hsla,
    hue: Hsla,
    window: &mut Window,
) {
    let (left, right) = (bounds.left(), bounds.right());
    let mut inside = PathBuilder::fill();
    inside.move_to(point(left, top));
    inside.line_to(point(right, to_top));
    inside.line_to(point(right, to_bottom));
    inside.line_to(point(left, bottom));
    inside.close();
    if let Ok(inside) = inside.build() {
        window.paint_path(inside, fill);
    }
    let half = edge / 2.;
    let lines = [
        (top + half, to_top + half),
        (bottom - half, to_bottom - half),
    ];
    for (from, to) in lines {
        let mut line = PathBuilder::stroke(edge);
        line.move_to(point(left, from));
        line.line_to(point(right, to));
        if let Ok(line) = line.build() {
            window.paint_path(line, hue);
        }
    }
}
