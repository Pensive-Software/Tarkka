//! One line of the editor's text: shaped, broken into rows when it wraps, painted with its
//! selection, cursor and highlights, and recorded so the editor can find text under the pointer.

use std::{cell::RefCell, ops::Range, rc::Rc};

use components::draw_again;
use gpui::{
    App, AvailableSpace, Bounds, ElementId, GlobalElementId, Hsla, LayoutId, Pixels, Point,
    ShapedLine, Style, TextAlign, TextStyle, WeakEntity, Window, fill, point, prelude::*, relative,
    size,
};
use theme::{ActiveTheme, Dp, dp};

use super::{
    Editor,
    display_line::DisplayLine,
    wrap::{WrapIndent, WrappedLine, row_count, stops},
};
use crate::text_editing::{GoesOn, SelectedRows};

const NEWLINE_WIDTH: Dp = dp(6.);
/// How close to the edge the cursor may get before the text scrolls sideways.
const SCROLL_MARGIN: Dp = dp(24.);

/// Where a line was painted last frame.
pub(super) struct LineLayout {
    pub line: usize,
    pub bounds: Bounds<Pixels>,
    /// The part of the window its text shows in.
    pub visible: Bounds<Pixels>,
    /// The cursor's offset and window position, when it's on this line and the editor has focus.
    pub cursor: Option<(usize, Point<Pixels>)>,
    wrapped: WrappedLine,
    line_height: Pixels,
}

impl LineLayout {
    /// `y` is a window position. Takes the nearest row when none is under it.
    fn row_at(&self, y: Pixels) -> usize {
        let row = ((y - self.bounds.top()) / self.line_height).max(0.) as usize;
        row.min(self.wrapped.rows.count() - 1)
    }

    /// `position` is a window position.
    pub fn offset_at(&self, position: Point<Pixels>, scroll_x: Pixels) -> usize {
        let x = position.x - self.bounds.left() + scroll_x;
        self.wrapped.offset_at(self.row_at(position.y), x)
    }

    /// `position` is a window position. `None` past the end of the text or over anchored text, such
    /// as an inlay hint.
    pub fn source_under(&self, position: Point<Pixels>, scroll_x: Pixels) -> Option<usize> {
        let x = position.x - self.bounds.left() + scroll_x;
        self.wrapped.source_under(self.row_at(position.y), x)
    }

    pub fn row_of(&self, offset: usize) -> usize {
        self.wrapped.position(offset).0
    }

    /// Includes its anchored text.
    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.wrapped.display.text
    }

    /// A window position. `offset` is clamped to this line.
    pub fn position_of(&self, offset: usize, scroll_x: Pixels) -> Point<Pixels> {
        let (row, x) = self.wrapped.position(offset);
        point(
            self.bounds.left() + x - scroll_x,
            self.bounds.top() + self.line_height * row as f32,
        )
    }

    /// The height of one of its rows.
    pub fn line_height(&self) -> Pixels {
        self.line_height
    }
}

pub(super) type Layouts = Rc<RefCell<Vec<LineLayout>>>;

/// Where a page of many documents painted the lines of their text last frame, each by its row in
/// the page.
#[derive(Default)]
pub(crate) struct PaintedLines(Layouts);

impl PaintedLines {
    /// Call before each frame that paints them.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// What of a document's text is at `position`, a window position: the line's row in the page,
    /// the byte, and which of the line's own rows that's on. `None` beside the text.
    pub fn under(&self, position: Point<Pixels>) -> Option<(usize, usize, usize)> {
        let layouts = self.0.borrow();
        let layout = (layouts.iter()).find(|layout| layout.bounds.contains(&position))?;
        let offset = layout.source_under(position, Pixels::ZERO)?;
        Some((layout.line, offset, layout.row_of(offset)))
    }

    /// Has the line in `row` of the page noted where it's painted.
    pub(super) fn note(&self, row: usize) -> LineInteraction {
        LineInteraction {
            line: row,
            selection: None,
            cursor: None,
            autoscroll: None,
            layouts: self.0.clone(),
            selected_rows: Rc::default(),
        }
    }

    /// What the line in `row` was painted as, with its hints.
    #[cfg(test)]
    pub fn text_of(&self, row: usize) -> Option<String> {
        let layouts = self.0.borrow();
        let layout = layouts.iter().find(|layout| layout.line == row)?;
        Some(layout.text().to_owned())
    }

    /// Where the byte `offset` of the line in `row` was painted.
    #[cfg(test)]
    pub fn position_of(&self, row: usize, offset: usize) -> Option<Point<Pixels>> {
        let layouts = self.0.borrow();
        let layout = layouts.iter().find(|layout| layout.line == row)?;
        Some(layout.position_of(offset, Pixels::ZERO))
    }
}

/// Shapes `display` in `style`, across boundaries that only change how it's painted.
pub(super) fn shape(display: &DisplayLine, style: &TextStyle, window: &Window) -> ShapedLine {
    let font_size = style.font_size.to_pixels(window.rem_size());
    let text = &display.text;
    let mut runs = display.runs();
    let text_system = window.text_system();
    let mut shaped = text_system.shape_line(text.clone(), font_size, &runs, None);
    if runs.windows(2).any(|pair| {
        pair[0].color != pair[1].color
            || pair[0].underline != pair[1].underline
            || pair[0].strikethrough != pair[1].strikethrough
    }) {
        for run in &mut runs {
            run.color = style.color;
            run.underline = None;
            run.strikethrough = None;
        }
        *shaped = text_system.layout_line(text, font_size, &runs, None);
    }
    shaped
}

fn space_width(style: &TextStyle, window: &Window) -> Pixels {
    let text_system = window.text_system();
    let font = text_system.resolve_font(&style.font());
    let size = style.font_size.to_pixels(window.rem_size());
    text_system
        .advance(font, size, ' ')
        .map_or(Pixels::ZERO, |advance| advance.width)
}

/// Lays the line out as a line element draws it.
pub(super) fn wrapped_line(
    display: Rc<DisplayLine>,
    wrap: Option<(WrapIndent, Pixels)>,
    style: &TextStyle,
    window: &Window,
) -> WrappedLine {
    let shaped = shape(&display, style, window);
    let stops = stops(&shaped).into();
    WrappedLine::new(display, shaped, stops, wrap, space_width(style, window))
}

pub(super) struct LineElement {
    pub display: Rc<DisplayLine>,
    /// The same line without its hints, which it's as tall as, and is drawn as when the hints would
    /// take it onto another row.
    pub as_tall_as: Option<Rc<DisplayLine>>,
    /// Document bytes filled behind the text and the selection, each in its color.
    pub fills: Vec<(Range<usize>, Hsla)>,
    pub scroll_x: Pixels,
    /// Where its rows after the first start when it wraps, or `None` to keep it on one row that
    /// scrolls sideways.
    pub wrap: Option<WrapIndent>,
    pub interaction: Option<LineInteraction>,
}

/// The part of the selection on one line.
pub(super) struct LineSelection {
    /// In document bytes.
    pub bytes: Range<usize>,
    /// Whether the line's break is selected too.
    pub past_end: bool,
    pub goes_on: GoesOn,
}

pub(super) struct LineInteraction {
    /// What [`LineLayout::line`] says it is.
    pub line: usize,
    pub selection: Option<LineSelection>,
    /// Where the cursor is on this line, while the editor has focus.
    pub cursor: Option<usize>,
    /// Set to scroll sideways so the cursor shows.
    pub autoscroll: Option<WeakEntity<Editor>>,
    pub layouts: Layouts,
    pub selected_rows: Rc<RefCell<SelectedRows>>,
}

/// A line shaped on one unbroken row, before it's broken into rows to fit its bounds.
pub(super) struct Shaped {
    line: Unbroken,
    /// Of [`LineElement::as_tall_as`].
    as_tall_as: Option<Unbroken>,
    space: Pixels,
}

#[derive(Clone)]
struct Unbroken {
    display: Rc<DisplayLine>,
    shaped: ShapedLine,
    stops: Rc<[(usize, Pixels)]>,
}

impl Unbroken {
    fn new(display: &Rc<DisplayLine>, style: &TextStyle, window: &Window) -> Self {
        let shaped = shape(display, style, window);
        Self {
            display: display.clone(),
            stops: stops(&shaped).into(),
            shaped,
        }
    }

    fn rows(&self, indent: WrapIndent, width: Pixels, space: Pixels) -> usize {
        row_count(&self.display.text, &self.stops, indent, width, space)
    }
}

/// A line broken into rows, and which of the editor's selected rows are its own.
pub(super) struct Placed {
    wrapped: WrappedLine,
    selected: Range<usize>,
}

impl Element for LineElement {
    type RequestLayoutState = Shaped;
    type PrepaintState = Option<Placed>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let line = Unbroken::new(&self.display, &style, window);
        let as_tall_as = (self.as_tall_as.as_ref())
            .filter(|_| self.wrap.is_some())
            .map(|display| Unbroken::new(display, &style, window));
        let space = space_width(&style, window);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout = {
            let unbroken = line.shaped.width;
            let line = as_tall_as.as_ref().unwrap_or(&line).clone();
            let wrap = self.wrap;
            // As tall as the rows it breaks into at the width it gets, and as wide as its text
            // where any width will do.
            window.request_measured_layout(style, move |known, available, _, _| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let rows = match wrap.zip(width) {
                    Some((indent, width)) => line.rows(indent, width, space),
                    None => 1,
                };
                size(width.unwrap_or(unbroken), line_height * rows as f32)
            })
        };
        (
            layout,
            Shaped {
                line,
                as_tall_as,
                space,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let (width, space) = (bounds.size.width, shaped.space);
        if let Some((without, indent)) = shaped.as_tall_as.take().zip(self.wrap)
            && shaped.line.rows(indent, width, space) > without.rows(indent, width, space)
        {
            self.display = without.display.clone();
            shaped.line = without;
        }
        let wrapped = WrappedLine::new(
            self.display.clone(),
            shaped.line.shaped.clone(),
            shaped.line.stops.clone(),
            self.wrap.map(|indent| (indent, width)),
            space,
        );
        let selected = self.place_selection(&wrapped, bounds, window);
        Some(Placed { wrapped, selected })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        placed: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(Placed { wrapped, selected }) = placed.take() else {
            return;
        };
        let line_height = window.line_height();
        let at = |row, x| self.place(row, x, bounds, line_height);
        for (bytes, color) in &self.fills {
            for (row, span) in wrapped.spans(self.display_range(bytes)) {
                window.paint_quad(fill(
                    Bounds::from_corners(
                        at(row, wrapped.x_on(row, span.start)),
                        at(row + 1, wrapped.x_on(row, span.end)),
                    ),
                    *color,
                ));
            }
        }
        if let Some(line) = &self.interaction {
            let radius = cx.density().radius_sm.to_pixels(window.rem_size());
            let color = cx.theme().colors.selection;
            let rows = line.selected_rows.borrow();
            for index in selected {
                rows.paint(index, radius, color, window);
            }
        }
        let mut pieces = wrapped.shaped.cursor();
        let pieces: Vec<_> = (0..wrapped.rows.count())
            .map(|row| pieces.take_until(wrapped.row_range(row).end))
            .collect();
        let origin = |row: usize| at(row, wrapped.rows.indent(row));
        for (row, piece) in pieces.iter().enumerate() {
            piece
                .paint_background(origin(row), line_height, TextAlign::Left, None, window, cx)
                .ok();
        }
        for (row, piece) in pieces.iter().enumerate() {
            piece
                .paint(origin(row), line_height, TextAlign::Left, None, window, cx)
                .ok();
        }
        let Some(line) = &self.interaction else {
            return;
        };
        let cursor = line.cursor.map(|cursor| {
            let (row, x) = wrapped.position(cursor);
            (cursor, at(row, x))
        });
        // A wrapped line never reaches past the edge, so it never scrolls sideways.
        if let Some((_, cursor)) = cursor
            && let Some(editor) = line.autoscroll.as_ref().filter(|_| self.wrap.is_none())
        {
            self.scroll_to_show(editor, cursor.x, bounds, window, cx);
        }
        line.layouts.borrow_mut().push(LineLayout {
            line: line.line,
            bounds,
            visible: window.content_mask().bounds,
            cursor,
            wrapped,
            line_height,
        });
    }
}

impl LineElement {
    /// Where `x` on `row` is in the window, from the left edge of a line at `bounds`.
    fn place(
        &self,
        row: usize,
        x: Pixels,
        bounds: Bounds<Pixels>,
        line_height: Pixels,
    ) -> Point<Pixels> {
        point(
            bounds.left() + x - self.scroll_x,
            bounds.top() + line_height * row as f32,
        )
    }

    /// Document bytes as display bytes.
    fn display_range(&self, bytes: &Range<usize>) -> Range<usize> {
        self.display.display_offset(bytes.start)..self.display.display_offset(bytes.end)
    }

    /// Adds the line's selected rows to the editor's, and returns which ones they are.
    fn place_selection(
        &self,
        wrapped: &WrappedLine,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Range<usize> {
        let Some(line) = &self.interaction else {
            return 0..0;
        };
        let mut rows = line.selected_rows.borrow_mut();
        let first = rows.len();
        if let Some(selection) = &line.selection {
            let last = wrapped.rows.count() - 1;
            let mut selected = self.display_range(&selection.bytes);
            let mut newline = Pixels::ZERO;
            if selection.past_end {
                newline = NEWLINE_WIDTH.to_pixels(window.rem_size());
                // The line's break is past any hint at its end.
                selected.end = wrapped.len();
            }
            let mut spans: Vec<_> = wrapped.spans(selected.clone()).collect();
            // The line break shows even with no text selected before it.
            if selection.past_end && spans.is_empty() {
                spans.push((last, selected.end..selected.end));
            }
            let line_height = window.line_height();
            let at = |row, x| self.place(row, x, bounds, line_height);
            for (row, span) in spans {
                let past = if row == last { newline } else { Pixels::ZERO };
                let (from, to) = (wrapped.x_on(row, span.start), wrapped.x_on(row, span.end));
                let goes_on = GoesOn {
                    above: selection.goes_on.above && row == 0,
                    below: selection.goes_on.below && row == last,
                };
                let row = Bounds::from_corners(at(row, from), at(row + 1, to + past));
                rows.push(row, goes_on, window);
            }
        }
        first..rows.len()
    }

    /// Scrolls from the next frame, since a change made while painting doesn't draw another.
    fn scroll_to_show(
        &self,
        editor: &WeakEntity<Editor>,
        cursor_x: Pixels,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let margin = SCROLL_MARGIN
            .to_pixels(window.rem_size())
            .min(bounds.size.width / 2.);
        let scroll_x = if cursor_x > bounds.right() - margin {
            self.scroll_x + (cursor_x - (bounds.right() - margin))
        } else if cursor_x < bounds.left() + margin {
            (self.scroll_x - (bounds.left() + margin - cursor_x)).max(Pixels::ZERO)
        } else {
            return;
        };
        editor
            .update(cx, |editor, cx| editor.set_scroll_x(scroll_x, cx))
            .ok();
        draw_again(window);
    }
}

#[cfg(test)]
mod tests;
