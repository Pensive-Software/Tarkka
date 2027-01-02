//! Paints a selection as one shape over the rows it covers, its corners rounded both where a row
//! sticks out past the next and where it falls short of it.

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, point};
use theme::HAIRLINE;

/// The parts of rows that are selected, in the window, from top to bottom. Each row is painted on
/// its own, since rows with backgrounds are, but is shaped by the ones above and below it. So
/// they're all added before any is painted.
#[derive(Default)]
pub(crate) struct SelectedRows(Vec<(Bounds<Pixels>, GoesOn)>);

/// Whether the selection goes on in the row right above and the one right below, which may be out
/// of view and never added. It's cut off square there rather than rounded as if it ended.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GoesOn {
    pub above: bool,
    pub below: bool,
}

impl SelectedRows {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Skips a row with nothing selected on it.
    pub fn push(&mut self, row: Bounds<Pixels>, goes_on: GoesOn, window: &Window) {
        let (from, to) = (row.origin, row.bottom_right());
        let row = Bounds::from_corners(window.pixel_snap_point(from), window.pixel_snap_point(to));
        if row.size.width <= Pixels::ZERO {
            return;
        }
        // Layout rounds a line's height up to a whole device pixel, so at a scale such as 125% the
        // next line can start a pixel below this row's text. The row above reaches down to it, so
        // no seam shows between them.
        if let Some((above, _)) = self.0.last_mut()
            && (row.top() - above.bottom()).abs() * window.scale_factor() < HAIRLINE * 1.5
        {
            above.size.height = row.top() - above.top();
        }
        self.0.push((row, goes_on));
    }

    /// The [`bends`] of the row that was added at `index`.
    pub fn bends(&self, index: usize, radius: Pixels) -> [Pixels; 4] {
        let (row, goes_on) = &self.0[index];
        let above = index.checked_sub(1).map(|above| &self.0[above].0);
        let below = self.0.get(index + 1).map(|(below, _)| below);
        // A neighbor as wide as the row itself leaves its corners square.
        let above = match above {
            Some(above) => Some(above).filter(|above| touch(above, row)),
            None => goes_on.above.then_some(row),
        };
        let below = match below {
            Some(below) => Some(below).filter(|below| touch(row, below)),
            None => goes_on.below.then_some(row),
        };
        bends(row, above, below, radius)
    }

    /// Paints the row that was added at `index`.
    pub fn paint(&self, index: usize, radius: Pixels, color: Hsla, window: &mut Window) {
        let (row, _) = self.0[index];
        let [top_left, top_right, bottom_right, bottom_left] = self.bends(index, radius);
        let (left, right, top, bottom) = (row.left(), row.right(), row.top(), row.bottom());
        let mut path = PathBuilder::fill();
        path.move_to(point(left + top_left, top));
        path.line_to(point(right - top_right, top));
        path.curve_to(point(right, top + top_right.abs()), point(right, top));
        path.line_to(point(right, bottom - bottom_right.abs()));
        path.curve_to(point(right - bottom_right, bottom), point(right, bottom));
        path.line_to(point(left + bottom_left, bottom));
        path.curve_to(point(left, bottom - bottom_left.abs()), point(left, bottom));
        path.line_to(point(left, top + top_left.abs()));
        path.curve_to(point(left + top_left, top), point(left, top));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Whether `below` carries on the shape of the row above it.
fn touch(above: &Bounds<Pixels>, below: &Bounds<Pixels>) -> bool {
    (above.bottom() - below.top()).abs() < HAIRLINE / 2.
        && above.left() < below.right()
        && below.left() < above.right()
}

/// How far each corner of `row` curves, clockwise from the top left: into the row where it's an
/// outer corner of the selection, and out of it, as a negative length, where the neighbor sticks
/// out further and the corner is an inner one.
fn bends(
    row: &Bounds<Pixels>,
    above: Option<&Bounds<Pixels>>,
    below: Option<&Bounds<Pixels>>,
    radius: Pixels,
) -> [Pixels; 4] {
    let room = radius.min(row.size.width / 2.).min(row.size.height / 2.);
    // `past` is how much further the row reaches than its neighbor. They share that step, so each
    // curves over half of it at most.
    let bend = |past: Option<Pixels>| match past {
        Some(past) => (past / 2.).clamp(-radius.min(row.size.height / 2.), room),
        None => room,
    };
    let left = |next: Option<&Bounds<Pixels>>| bend(next.map(|next| next.left() - row.left()));
    let right = |next: Option<&Bounds<Pixels>>| bend(next.map(|next| row.right() - next.right()));
    [left(above), right(above), right(below), left(below)]
}

#[cfg(test)]
impl SelectedRows {
    pub fn bounds(&self) -> Vec<Bounds<Pixels>> {
        self.0.iter().map(|(row, _)| *row).collect()
    }
}

#[cfg(test)]
mod tests;
