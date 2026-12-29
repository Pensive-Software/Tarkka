//! Where each row of the page is, whether or not it's been drawn.

use gpui::{Pixels, Window};

/// The top of every row, then the bottom of the last.
pub(super) struct Geometry(Vec<Pixels>);

impl Default for Geometry {
    fn default() -> Self {
        Self::new([])
    }
}

impl Geometry {
    pub fn new(heights: impl IntoIterator<Item = Pixels>) -> Self {
        Self::stacked(Pixels::ZERO, heights, |top| top)
    }

    /// The rows start `above` down, each on a whole pixel of the display. Adding up thousands of
    /// heights is off by a little more each time, which would leave a gap or an overlap between
    /// some rows.
    pub fn under(
        above: Pixels,
        heights: impl IntoIterator<Item = Pixels>,
        window: &Window,
    ) -> Self {
        Self::stacked(above, heights, |top| window.pixel_snap(top))
    }

    fn stacked(
        above: Pixels,
        heights: impl IntoIterator<Item = Pixels>,
        placed: impl Fn(Pixels) -> Pixels,
    ) -> Self {
        let mut top = placed(above);
        let mut tops = vec![top];
        tops.extend(heights.into_iter().map(|height| {
            top = placed(top + height);
            top
        }));
        Self(tops)
    }

    pub fn rows(&self) -> usize {
        self.0.len() - 1
    }

    pub fn top(&self, row: usize) -> Pixels {
        self.0[row]
    }

    pub fn bottom(&self, row: usize) -> Pixels {
        self.0[row + 1]
    }

    pub fn height(&self) -> Pixels {
        self.0.last().copied().unwrap_or_default()
    }

    /// Takes the first or last row when `y` is past them.
    pub fn row_at(&self, y: Pixels) -> usize {
        let after = self.0.partition_point(|top| *top <= y);
        after.saturating_sub(1).min(self.rows().saturating_sub(1))
    }
}
