//! A table in markdown, on a full grid of lines, which scrolls sideways when it's wider than
//! there's room for.

use gpui::{AnyElement, App, ElementId, FontWeight, Pixels, Window, div, prelude::*};
use markdown::{Align, Table, Text};
use theme::{Dp, dp};

use super::Drawing;
use crate::{
    child_id,
    prose::{Prose, styled_width},
    scroll_box::ScrollBox,
};

const PADDING_X: Dp = dp(12.);
const PADDING_Y: Dp = dp(5.);
/// How narrow a column may get before the table scrolls instead, unless what's in it is narrower.
const NARROW: Dp = dp(280.);

impl Drawing<'_> {
    pub(super) fn table(
        &self,
        table: &Table,
        id: ElementId,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let rem = window.rem_size();
        let strong = Some(FontWeight::SEMIBOLD);
        // The room around the text, the line after it and a pixel to spare, since layout may round
        // the text's width down.
        let around = (PADDING_X * 2. + dp(2.)).to_pixels(rem);
        let widest = |column: usize, window: &Window, cx: &App| {
            let title = table.titles.get(column);
            let title = title.map(|title| styled_width(title, self.text, strong, window, cx));
            let cells = table.rows.iter().map(|row| &row[column]);
            let cells = cells.map(|cell| styled_width(cell, self.text, None, window, cx));
            around
                + title
                    .into_iter()
                    .chain(cells)
                    .fold(Pixels::ZERO, Pixels::max)
        };
        let columns = (0..table.columns.len()).map(|column| widest(column, window, cx));
        let columns: Vec<_> = columns.collect();
        let columns = fitted(
            &columns,
            width - dp(2.).to_pixels(rem),
            NARROW.to_pixels(rem),
        );

        let titles = (!table.titles.is_empty()).then_some((&table.titles, true));
        let rows = titles
            .into_iter()
            .chain(table.rows.iter().map(|row| (row, false)));
        let rows = rows.enumerate().map(|(at, (cells, titles))| {
            let cells = cells.iter().enumerate().map(|(column, text)| {
                let id = child_id(&id, format!("{at}-{column}"));
                self.cell(text.clone(), id, table.columns[column])
                    .w(columns[column])
                    .when(column > 0, |cell| cell.border_l_1())
            });
            let cells: Vec<_> = cells.collect();
            div()
                .flex()
                .border_color(self.colors.border)
                .when(at > 0, |row| row.border_t_1())
                .when(titles, |row| {
                    row.bg(self.colors.surface_raised)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(self.colors.text_strong)
                })
                .children(cells)
        });
        let rows: Vec<_> = rows.collect();
        let whole = columns.iter().copied().sum::<Pixels>();
        let grid = div().flex().flex_col().w(whole).children(rows);
        ScrollBox::new(id.clone(), grid)
            .background(|colors| colors.surface_app)
            .fits()
            .hovered(self.look.pointed)
            .into_any_element()
    }

    fn cell(&self, text: Text, id: ElementId, align: Align) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .px(PADDING_X)
            .py(PADDING_Y)
            .border_color(self.colors.border)
            .map(|cell| match align {
                Align::Start => cell,
                Align::Center => cell.justify_center(),
                Align::End => cell.justify_end(),
            })
            .child(Prose::new(id, text))
    }
}

/// How wide to make columns that would each be `widest` wide on their own. When they don't fit in
/// `room`, the widest ones wrap, but none to less than `narrow`.
fn fitted(widest: &[Pixels], room: Pixels, narrow: Pixels) -> Vec<Pixels> {
    // The widest any column may be for all of them to fit.
    let mut sorted = widest.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("a width is a number"));
    let mut left = room;
    let mut most = None;
    for (index, &width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - index) as f32;
        if width > share {
            most = Some(share.max(narrow));
            break;
        }
        left -= width;
    }
    let most = most.unwrap_or(room);
    widest.iter().map(|&width| width.min(most)).collect()
}

#[cfg(test)]
mod tests;
