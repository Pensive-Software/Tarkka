//! An accepted side's lines on their way across the panes into the result.

use std::ops::Range;

use gpui::Task;
use model::ConflictSide;

use super::{PaneView, nth_side, own_lines};
use crate::editor::side_lines::SideLine;

/// Where the lines crossing from a side into the result land.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::editor) struct Landing {
    /// The conflict they're in.
    pub(in crate::editor) conflict: usize,
    /// Which rows under its bar they land on.
    pub(in crate::editor) rows: Range<usize>,
}

/// An accepted side's lines on their way into the result.
pub(super) struct Sliding {
    from: ConflictSide,
    to: Landing,
    /// Names the animation, so the next slide starts from its beginning.
    nth: usize,
    _landed: Task<()>,
}

/// A line on its way from a side into the result, by the rows under the conflict's bar that it
/// starts and lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) struct Crossing {
    pub(in crate::editor) line: SideLine,
    pub(in crate::editor) starts: usize,
    pub(in crate::editor) lands: usize,
}

impl Crossing {
    /// The row that draws it: the lower of the two, so no later row is drawn over it.
    fn drawn_on(&self) -> usize {
        self.starts.max(self.lands)
    }

    /// How many rows above the one that draws it it starts, and lands.
    pub(in crate::editor) fn up(&self) -> [usize; 2] {
        [self.starts, self.lands].map(|row| self.drawn_on() - row)
    }
}

impl PaneView {
    /// Starts the lines `from` a side crossing into the result, where they land at `to`. `land`
    /// makes what lands them, given the slide's number to pass to [`Self::land`].
    pub(in crate::editor) fn slide(
        &mut self,
        from: ConflictSide,
        to: Landing,
        land: impl FnOnce(usize) -> Task<()>,
    ) {
        self.slides += 1;
        let nth = self.slides;
        self.sliding = Some(Sliding {
            from,
            to,
            nth,
            _landed: land(nth),
        });
    }

    /// Lands the `nth` slide, if it's still the one under way. Whether it was.
    pub(in crate::editor) fn land(&mut self, nth: usize) -> bool {
        let landing = self.sliding.as_ref().is_some_and(|it| it.nth == nth);
        if landing {
            self.sliding = None;
        }
        landing
    }

    /// Drops a slide under way, as an edit does, since its lines may have moved.
    pub(in crate::editor) fn stop_sliding(&mut self) {
        self.sliding = None;
    }

    /// Where lines are crossing into the result, and from which side.
    #[cfg(test)]
    pub(in crate::editor) fn sliding(&self) -> Option<(ConflictSide, Landing)> {
        let sliding = self.sliding.as_ref()?;
        Some((sliding.from, sliding.to.clone()))
    }

    /// The slide under way: which it is, the side it's from and where it lands.
    pub(in crate::editor) fn opening(&self) -> Option<(usize, ConflictSide, &Landing)> {
        let sliding = self.sliding.as_ref()?;
        Some((sliding.nth, sliding.from, &sliding.to))
    }

    /// The lines crossing into the result.
    pub(in crate::editor) fn crossings(&self) -> impl Iterator<Item = Crossing> + '_ {
        let slide = self.opening().zip(self.sided.as_ref());
        let lines = slide.and_then(|((_, from, to), (_, sided))| {
            let conflict = sided.conflicts.get(to.conflict)?;
            Some(own_lines(&conflict.sides[nth_side(from)]).zip(to.rows.clone()))
        });
        let lines = lines.into_iter().flatten();
        lines.map(|((starts, line), lands)| Crossing {
            line,
            starts,
            lands,
        })
    }

    /// The line crossing into the result that the `index`th row draws.
    pub(in crate::editor) fn crossing(&self, index: usize) -> Option<Crossing> {
        let (_, _, to) = self.opening()?;
        let band = self.in_band(index)?;
        let row = band.down.checked_sub(1)?;
        (self.crossings()).find(|it| band.conflict == to.conflict && it.drawn_on() == row)
    }

    /// Whether a line crossing into the result has yet to land on the `index`th row.
    pub(in crate::editor) fn awaits(&self, index: usize) -> bool {
        let landing = self.sliding.as_ref().map(|sliding| &sliding.to);
        landing.zip(self.in_band(index)).is_some_and(|(to, band)| {
            band.conflict == to.conflict && to.rows.contains(&band.down.wrapping_sub(1))
        })
    }
}
