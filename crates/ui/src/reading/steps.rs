//! Where a step forward or back goes: through a change taller than the page a screen at a time,
//! then from change to change across every file.

use std::ops::Range;

use gpui::{Pixels, Window};
use theme::{Density, Dp, dp};

use super::{
    geometry::Geometry,
    lines::{Change, Lines},
};

/// Where a change lands, below the top of the page, so what's above it shows too.
const LANDING: Dp = dp(130.);
/// A change is where the page landed within this much, since a landing falls on a fraction of a
/// pixel.
const TOLERANCE: Dp = dp(4.);

/// The part of the page to read in: under the header that stays at the top, over the step bar.
#[derive(Clone, Copy)]
pub(super) struct Band {
    pub scroll: Pixels,
    pub top: Pixels,
    pub bottom: Pixels,
}

impl Band {
    pub fn height(&self) -> Pixels {
        self.bottom - self.top
    }
}

/// The lengths steps go by, at the window's zoom.
#[derive(Clone, Copy)]
pub(super) struct Lengths {
    pub header: Pixels,
    pub line: Pixels,
    pub landing: Pixels,
    pub tolerance: Pixels,
}

impl Lengths {
    pub fn new(header: Dp, density: &Density, window: &Window) -> Self {
        let rem = window.rem_size();
        Self {
            header: header.to_pixels(rem),
            line: density.code.line_height.to_pixels(rem),
            landing: LANDING.to_pixels(rem),
            tolerance: TOLERANCE.to_pixels(rem),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Next {
    /// More of the change being read, with how many of its lines are still below.
    More {
        scroll: Pixels,
        lines: usize,
    },
    Change(usize),
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Back {
    /// An earlier screen of the change being read.
    More(Pixels),
    Change(usize),
    Start,
}

pub(super) struct Steps<'a> {
    pub lines: &'a Lines,
    pub geometry: &'a Geometry,
    pub lengths: Lengths,
}

impl Steps<'_> {
    /// How far to scroll for `change` to land with its file's header or what's above it in view.
    /// Comments on the whole file don't count as above it, so they show from their top.
    pub fn landing(&self, change: usize) -> Pixels {
        let Change { file, rows } = &self.lines.changes[change];
        let landing = self.landing_at(*file, rows.start);
        let header = self.geometry.top(self.lines.header(*file));
        let on_file = self.lines.under_header(*file);
        let comments = self.geometry.top(on_file.end) - self.geometry.top(on_file.start);
        match landing - comments <= header {
            true => header,
            false => landing,
        }
    }

    pub fn landing_at(&self, file: usize, row: usize) -> Pixels {
        let header = self.geometry.top(self.lines.header(file));
        header.max(self.geometry.top(row) - self.lengths.landing)
    }

    fn rows(&self, change: usize) -> Range<usize> {
        self.lines.changes[change].rows.clone()
    }

    pub fn next(&self, current: usize, band: Band) -> Next {
        let Lengths {
            header,
            line,
            tolerance,
            ..
        } = self.lengths;
        if self.lines.changes.is_empty() {
            return Next::Done;
        }
        let rows = self.rows(current);
        // On a page shorter than where changes land, it's still below once it's been stepped to.
        let ahead = self.landing(current) > band.scroll + tolerance;
        if ahead && self.geometry.top(rows.start) >= band.bottom {
            return Next::Change(current);
        }
        let below = self.geometry.bottom(rows.end - 1) > band.bottom + tolerance;
        if below {
            // The first row that doesn't fit goes to the top, under a line already read.
            let row = self
                .geometry
                .row_at(band.bottom + tolerance)
                .clamp(rows.start, rows.end - 1);
            let scroll = self.geometry.top(row) - header - line;
            return Next::More {
                // A row taller than the page goes by a screen at a time.
                scroll: match scroll > band.scroll + tolerance {
                    true => scroll,
                    false => band.scroll + band.height() - line,
                },
                lines: self.lines.rows[row..rows.end]
                    .iter()
                    .filter(|row| row.changed)
                    .count(),
            };
        }
        if current + 1 < self.lines.changes.len() {
            return Next::Change(current + 1);
        }
        Next::Done
    }

    pub fn back(&self, current: usize, band: Band) -> Back {
        if self.lines.changes.is_empty() {
            return Back::Start;
        }
        let top = self.geometry.top(self.rows(current).start);
        if top < band.top - self.lengths.tolerance {
            let screen = band.scroll - band.height() + self.lengths.line;
            return Back::More(self.landing(current).max(screen));
        }
        match current.checked_sub(1) {
            Some(before) => Back::Change(before),
            None => Back::Start,
        }
    }
}

#[cfg(test)]
mod tests;
