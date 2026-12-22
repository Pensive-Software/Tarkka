//! A field's text as it's laid out, for painting it and for finding places in it: one row, or
//! wrapped to the field's width over as many as it takes.

use std::ops::Range;

use gpui::{
    App, Bounds, Pixels, Point, SharedString, Size, TextAlign, TextRun, Window, WrappedLine, point,
    size,
};

pub(super) struct Laid {
    pub text: SharedString,
    /// Each line with the offset it starts at and how far down it is.
    lines: Vec<(usize, Pixels, WrappedLine)>,
    line_height: Pixels,
}

impl Laid {
    /// Lays out `text` in `runs`, breaking its lines to fit `width` if there is one.
    pub fn new(
        text: SharedString,
        runs: &[TextRun],
        width: Option<Pixels>,
        window: &Window,
    ) -> Self {
        let line_height = window.line_height();
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let shaped = window
            .text_system()
            .shape_text(text.clone(), font_size, runs, width, None)
            .unwrap_or_default();
        let (mut start, mut top) = (0, Pixels::ZERO);
        let lines = shaped
            .into_iter()
            .map(|line| {
                let placed = (start, top, line);
                start += placed.2.len() + 1;
                top += placed.2.size(line_height).height;
                placed
            })
            .collect();
        Self {
            text,
            lines,
            line_height,
        }
    }

    pub fn size(&self) -> Size<Pixels> {
        let sizes = self.lines.iter().map(|line| line.2.size(self.line_height));
        sizes.fold(Size::default(), |all, line| {
            size(all.width.max(line.width), all.height + line.height)
        })
    }

    /// The top left of the character at `offset`, from the text's own.
    pub fn position(&self, offset: usize) -> Point<Pixels> {
        let line = self.lines.partition_point(|line| line.0 <= offset);
        let Some((start, top, line)) = self.lines.get(line.saturating_sub(1)) else {
            return Point::default();
        };
        let at = line.position_for_index((offset - start).min(line.len()), self.line_height);
        at.unwrap_or_default() + point(Pixels::ZERO, *top)
    }

    /// The offset closest to `position`, from the text's top left.
    pub fn offset_at(&self, position: Point<Pixels>) -> usize {
        if position.y < Pixels::ZERO {
            return 0;
        }
        if position.y >= self.size().height {
            return self.text.len();
        }
        let line = self.lines.partition_point(|line| line.1 <= position.y);
        let Some((start, top, line)) = self.lines.get(line.saturating_sub(1)) else {
            return 0;
        };
        let within = point(position.x, position.y - *top);
        let (Ok(offset) | Err(offset)) = line.closest_index_for_position(within, self.line_height);
        start + offset
    }

    /// The offset `rows` rows below `offset`, or above it, as close to `x` as that row has. The
    /// ends of the text are past its first and last rows.
    pub fn vertical(&self, offset: usize, rows: isize, x: Pixels) -> usize {
        let middle = self.position(offset).y + self.line_height / 2.;
        self.offset_at(point(x, middle + self.line_height * rows as f32))
    }

    /// What `range` covers, a rectangle for each row, in a field `width` wide.
    pub fn rows(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let (start, end) = (self.position(range.start), self.position(range.end));
        let row = |y, from: Pixels, to: Pixels| {
            Bounds::new(point(from, y), size(to - from, self.line_height))
        };
        let below = ((end.y - start.y) / self.line_height).round() as usize;
        if below == 0 {
            return vec![row(start.y, start.x, end.x)];
        }
        let middle =
            (1..below).map(|at| row(start.y + self.line_height * at as f32, Pixels::ZERO, width));
        std::iter::once(row(start.y, start.x, width))
            .chain(middle)
            .chain([row(end.y, Pixels::ZERO, end.x)])
            .collect()
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        for (_, top, line) in &self.lines {
            let origin = origin + point(Pixels::ZERO, *top);
            line.paint(origin, self.line_height, TextAlign::Left, None, window, cx)
                .ok();
        }
    }
}
