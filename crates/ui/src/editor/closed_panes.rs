//! What the editor puts in the panes when they close over an empty result: each conflict, each
//! pane's cells, and the lines on their way into the result.

use components::{ClosedConflict, ClosedPanes, CrossingLine, Opening};
use gpui::{AnyElement, App, WeakEntity, Window, div, prelude::*};
use model::ConflictSide;

use super::{
    Editor,
    pane_render::{EMPTY_RESULT, EmptyResult, pane, result_line},
    panes::SideCell,
    read_only::Look,
    rows::Row,
    side_lines::SIDES,
};

impl Editor {
    /// Follows whether the panes close over an empty result, which changes how tall rows are.
    pub(super) fn follow_empty_result(&mut self, cx: &App) {
        let closes =
            self.shows_panes() && EMPTY_RESULT.get_in(self.scope, cx) == EmptyResult::Closed;
        if self.panes.closes != closes {
            self.panes.closes = closes;
            self.list.remeasure();
        }
    }

    /// The panes over the list's rows, when they close over an empty result.
    pub(super) fn render_closed_panes(&self, this: &WeakEntity<Self>) -> Option<ClosedPanes> {
        if !self.panes.closes {
            return None;
        }
        let conflicts = self.panes.bands().iter().enumerate().map(|(nth, rows)| {
            let [ours, theirs] = SIDES.map(|side| self.conflicts.answer(nth, side));
            let [our_lines, their_lines] = self.panes.shown_lines(nth);
            ClosedConflict {
                rows: rows.clone(),
                lines: [our_lines, self.result_lines(nth), their_lines],
                result_bar: self.conflicts.deletes_file(),
                answers: [ours, self.conflicts.outcome(nth), theirs],
            }
        });
        let opening = self.panes.opening().and_then(|(nth, from, landing)| {
            let first = self.panes.bands().get(landing.conflict)?.start + 1;
            let lines = self.panes.crossings().map(|crossing| {
                let this = this.clone();
                CrossingLine {
                    from: first + crossing.starts,
                    to: first + crossing.lands,
                    line: Box::new(move |window, cx| {
                        let line = this.upgrade().and_then(|editor| {
                            let (editor, cx) = (editor.read(cx), &*cx);
                            let text = editor.conflicts.unsettled();
                            let look = Look::Plain;
                            editor.conflict_line(text, crossing.line, from, look, window, cx)
                        });
                        div().children(line.map(result_line)).into_any_element()
                    }),
                }
            });
            Some(Opening {
                nth,
                conflict: landing.conflict,
                from: pane(from),
                lines: lines.collect(),
            })
        });
        let this = this.clone();
        let cell = move |row, pane, window: &mut Window, cx: &mut App| {
            let editor = this.upgrade()?;
            editor.read(cx).closed_cell(row, pane, &this, window, cx)
        };
        let state = self.panes.closed.clone();
        let panes = ClosedPanes::new(self.list.clone(), state, conflicts.collect(), cell);
        Some(panes.current(self.conflicts.current()).opening(opening))
    }

    /// What the `index`th row has in a pane, by where the pane is from the left. None where it has
    /// nothing in a conflict, which the pane then closes over.
    pub(super) fn closed_cell(
        &self,
        index: usize,
        pane: usize,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let (row, [ours, theirs]) = self.panes.row(index)?;
        let (cell, side) = match pane {
            0 => (ours, ConflictSide::Ours),
            2 => (theirs, ConflictSide::Theirs),
            _ => {
                let empty = match row {
                    Row::Bar { .. } => !self.conflicts.deletes_file(),
                    Row::Band { conflict, nth } => *nth >= self.result_lines(*conflict),
                    _ => false,
                };
                return (!empty).then(|| self.render_center(index, this, window, cx));
            }
        };
        let empty = matches!(row, Row::Band { .. } | Row::Line { .. })
            && cell == SideCell::Gap
            && self.panes.in_band(index).is_some();
        (!empty).then(|| self.render_side(index, cell, side, this, window, cx))
    }

    /// How many lines the result shows in the `conflict`th that shows: what it left once it's
    /// settled, and until then those of the side accepted first.
    pub(super) fn result_lines(&self, conflict: usize) -> usize {
        let Some(framed) = self.conflicts.framed().get(conflict) else {
            return 0;
        };
        match framed.landed {
            Some(_) => framed.result.len(),
            None => {
                let first = self.conflicts.accepted(conflict).next();
                first.map_or(0, |side| framed.conflict.side(side).len())
            }
        }
    }
}
