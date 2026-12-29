//! What each pane has on its rows, laid out only once something asks how tall it is.

use std::collections::HashMap;

use gpui::{AnyElement, App, AvailableSpace, Pixels, Window, div, point, prelude::*, size};
use theme::ActiveTheme;

use super::{
    Cell, Drawing, RESULT, exactly,
    layout::Layout,
    opening::Moving,
    walk::{Heights, Walk},
};

/// The cells while the panes find out which are in view.
pub(super) struct Cells<'a> {
    pub layout: &'a Layout<'a>,
    pub moving: Option<Moving>,
    cell: &'a Cell,
    made: Made,
    window: &'a mut Window,
    cx: &'a mut App,
}

/// The cells laid out so far and how tall each is, by its row and pane.
#[derive(Default)]
pub(super) struct Made(HashMap<(usize, usize), (Option<AnyElement>, Pixels)>);

impl<'a> Cells<'a> {
    pub fn new(
        layout: &'a Layout<'a>,
        cell: &'a Cell,
        window: &'a mut Window,
        cx: &'a mut App,
    ) -> Self {
        Self {
            layout,
            moving: None,
            cell,
            made: Made::default(),
            window,
            cx,
        }
    }

    /// How tall what `pane` has on `row` is, before a result that's opening cuts it off.
    pub fn natural(&mut self, row: usize, pane: usize) -> Pixels {
        if !self.layout.shows(row, pane) {
            return Pixels::ZERO;
        }
        if let Some((_, height)) = self.made.0.get(&(row, pane)) {
            return *height;
        }
        let Some(cell) = (self.cell)(row, pane, self.window, self.cx) else {
            return Pixels::ZERO;
        };
        let mut cell = div().w_full().child(cell).into_any_element();
        let room = size(self.layout.widths[pane].into(), AvailableSpace::MinContent);
        let height = cell.layout_as_root(room, self.window, self.cx).height;
        self.made.0.insert((row, pane), (Some(cell), height));
        height
    }

    pub fn finish(self) -> (Made, Option<Moving>) {
        (self.made, self.moving)
    }
}

impl Heights for Cells<'_> {
    fn full(&mut self, row: usize) -> Pixels {
        let natural = [0, 1, 2].map(|pane| self.natural(row, pane));
        natural.into_iter().fold(Pixels::ZERO, Pixels::max)
    }

    /// Outside a conflict the panes stay level.
    fn own(&mut self, row: usize, pane: usize) -> Pixels {
        let Some(at) = self.layout.conflict_at(row) else {
            return self.full(row);
        };
        let natural = self.natural(row, pane);
        if pane != RESULT {
            return natural;
        }
        let conflict = &self.layout.conflicts[at];
        let closed = conflict.lines[RESULT] == 0 && !conflict.result_bar;
        let own = match row == conflict.rows.start && closed {
            true => self.layout.edge,
            false => natural,
        };
        match self.moving.as_ref().filter(|it| it.conflict == at) {
            Some(moving) => moving.height(row, &conflict.rows, own),
            None => own,
        }
    }

    fn snap(&self, y: Pixels) -> Pixels {
        self.window.pixel_snap(y)
    }
}

impl Made {
    /// Places the cells in view, but for the lines of the result that are still `moving` there.
    pub fn place(
        mut self,
        walks: &[Walk; 3],
        layout: &Layout,
        moving: Option<&Moving>,
        drawing: &mut Drawing,
    ) {
        let gap = drawing.cx.theme().colors.surface_panel;
        for (pane, walk) in walks.iter().enumerate() {
            for row in walk.rows().filter(|row| layout.shows(*row, pane)) {
                let tall = |pane| self.0.get(&(row, pane)).map_or(Pixels::ZERO, |it| it.1);
                let (top, natural) = (walk.top(row), tall(pane));
                let full = [0, 1, 2].map(tall).into_iter().fold(natural, Pixels::max);
                if natural < full && layout.conflict_at(row).is_none() {
                    let at = point(layout.starts[pane], top + natural);
                    let room = exactly(layout.widths[pane], full - natural);
                    drawing.place(div().size_full().bg(gap), at, room);
                }
                let awaited = pane == RESULT && moving.is_some_and(|it| it.lands_on(row));
                let cell = self.0.get_mut(&(row, pane)).and_then(|it| it.0.take());
                if let Some(cell) = cell.filter(|_| !awaited) {
                    drawing.place_laid_out(cell, point(layout.starts[pane], top));
                }
            }
        }
    }
}
