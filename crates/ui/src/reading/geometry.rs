//! Where each row of the page is, for drawing only the rows on screen and stepping to any of
//! them, drawn yet or not.

use gpui::Pixels;

/// The top of every row, then the bottom of the last.
pub(super) struct Geometry(Vec<Pixels>);

impl Default for Geometry {
    fn default() -> Self {
        Self::new([])
    }
}

impl Geometry {
    pub fn new(heights: impl IntoIterator<Item = Pixels>) -> Self {
        let mut top = Pixels::ZERO;
        let mut tops = vec![top];
        tops.extend(heights.into_iter().map(|height| {
            top += height;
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

    /// How tall the rows are together.
    pub fn height(&self) -> Pixels {
        self.0.last().copied().unwrap_or_default()
    }

    /// The row at `y`, or the first or last when it's past them.
    pub fn row_at(&self, y: Pixels) -> usize {
        let after = self.0.partition_point(|top| *top <= y);
        after.saturating_sub(1).min(self.rows().saturating_sub(1))
    }
}
