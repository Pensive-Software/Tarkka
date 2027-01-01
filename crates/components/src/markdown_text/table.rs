//! A table in markdown, on a full grid of lines, which scrolls sideways when it's wider than
//! there's room for.

use gpui::{AnyElement, App, Div, ElementId, FontWeight, Pixels, Window, div, prelude::*};
use markdown::{Align, Block, Table, TableCell};
use theme::{Dp, dp};

use super::{Drawing, GAP, images::Row};
use crate::{child_id, prose::styled_width, scroll_box::ScrollBox};

const PADDING_X: Dp = dp(12.);
const PADDING_Y: Dp = dp(5.);
/// How narrow a column may get before the table scrolls instead, unless what's in it is narrower.
const NARROW: Dp = dp(280.);
/// How narrow an image may get, so that two or three of them fit side by side.
pub(super) const NARROW_IMAGE: Dp = dp(200.);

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
        // The room around the text, the line after it and a pixel to spare, since layout may round
        // the text's width down.
        let around = (PADDING_X * 2. + dp(2.)).to_pixels(rem);
        let titles = (!table.titles.is_empty()).then_some((&table.titles, true));
        let rows = table.rows.iter().map(|row| (row, false));
        let rows: Vec<_> = titles.into_iter().chain(rows).collect();
        let mut columns = vec![around; table.columns.len()];
        // Columns share the room by these, so that none changes width when an image in another loads.
        // That would change how tall the rows above are, and move what's being read.
        let mut most = columns.clone();
        for (cells, titles) in &rows {
            let weight = titles.then_some(FontWeight::SEMIBOLD);
            for ((column, most), cell) in columns.iter_mut().zip(&mut most).zip(*cells) {
                for block in cell.iter().filter(|block| self.shows(block)) {
                    let (wanted, at_most) = self.content_width(block, weight, width, window, cx);
                    *column = (*column).max(around + wanted);
                    *most = (*most).max(around + at_most);
                }
            }
        }
        let has_images = |cells: &[TableCell]| {
            let mut blocks = cells.iter().flatten();
            blocks.any(|block| matches!(block, Block::Images(..)))
        };
        let widest = share(
            most,
            width - dp(2.).to_pixels(rem),
            match rows.iter().any(|(cells, _)| has_images(cells)) {
                true => around + NARROW_IMAGE.to_pixels(rem),
                false => NARROW.to_pixels(rem),
            },
        );
        let columns: Vec<_> = columns.into_iter().map(|width| width.min(widest)).collect();

        let rows = rows.into_iter();
        let rows = rows.take_while(|(cells, _)| self.goes_on(has_images(cells)));
        let rows = rows.enumerate().map(|(at, (cells, titles))| {
            let cells = cells.iter().enumerate().map(|(column, cell)| {
                let id = child_id(&id, format!("{at}-{column}"));
                let style = (
                    titles.then_some(FontWeight::SEMIBOLD),
                    table.columns[column],
                );
                self.cell(cell, style, id, columns[column] - around, window, cx)
                    .w(columns[column])
                    .when(column > 0, |cell| cell.border_l_1())
                    .map(|cell| match table.columns[column] {
                        Align::Start => cell.items_start(),
                        Align::Center => cell.items_center(),
                        Align::End => cell.items_end(),
                    })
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
        ScrollBox::new(id.clone(), grid).fits().into_any_element()
    }

    /// How wide a cell's `block` would be on its own in a table `width` wide, and how wide it may get once
    /// its images load.
    fn content_width(
        &self,
        block: &Block,
        weight: Option<FontWeight>,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> (Pixels, Pixels) {
        match block {
            Block::Paragraph(text) => {
                let text = styled_width(text, self.text, weight, window, cx);
                (text, text)
            }
            Block::Images(images, words) => {
                self.images_width(images, words, weight, width, window, cx)
            }
            _ => Default::default(),
        }
    }

    fn cell(
        &self,
        cell: &TableCell,
        (weight, align): (Option<FontWeight>, Align),
        id: ElementId,
        room: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let blocks = cell.iter().filter(|block| self.shows(block));
        let blocks = blocks.enumerate().map(|(index, block)| {
            let id = child_id(&id, index.to_string());
            match block {
                Block::Images(images, words) if !self.look.only_words => {
                    let row = Row {
                        images,
                        words,
                        weight,
                        align,
                    };
                    div().w_full().child(self.images(row, id, room, window, cx))
                }
                _ => div()
                    .max_w_full()
                    .child(self.block(block, id, room, window, cx)),
            }
        });
        let blocks: Vec<_> = blocks.collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(GAP)
            .px(PADDING_X)
            .py(PADDING_Y)
            // An empty one is as tall as a line too.
            .min_h(self.text.line_height + PADDING_Y * 2.)
            .border_color(self.colors.border)
            .children(blocks)
    }
}

/// The widest a column may be for all of them to fit in `room`, when each would be as wide as `widths` has it
/// on its own. That's never less than `narrow`.
fn share(mut widths: Vec<Pixels>, room: Pixels, narrow: Pixels) -> Pixels {
    widths.sort_by(|a, b| a.partial_cmp(b).expect("a width is a number"));
    let mut left = room;
    for (index, &width) in widths.iter().enumerate() {
        let share = left / (widths.len() - index) as f32;
        if width > share {
            return share.max(narrow);
        }
        left -= width;
    }
    room
}

#[cfg(test)]
mod tests;
