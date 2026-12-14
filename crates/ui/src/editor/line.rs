//! One line of the editor's text: shaped, broken into rows when it wraps, painted with its
//! selection, cursor and highlights, and recorded so the editor can find text under the pointer.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, ElementId, GlobalElementId, Hsla, LayoutId, Pixels, Point,
    ShapedLine, Style, TextAlign, TextStyle, WeakEntity, Window, fill, point, prelude::*, relative,
    size,
};
use theme::{ActiveTheme, CARET, Dp, dp};

use super::{
    Editor,
    display_line::DisplayLine,
    wrap::{WrapIndent, WrappedLine, row_count, stops},
};

/// How wide a selected line ending shows.
const NEWLINE_WIDTH: Dp = dp(6.);
/// How close to the edge the cursor may get before the text scrolls sideways.
const SCROLL_MARGIN: Dp = dp(24.);

/// Where a line was painted last frame.
pub(super) struct LineLayout {
    pub line: usize,
    pub bounds: Bounds<Pixels>,
    wrapped: WrappedLine,
    line_height: Pixels,
}

impl LineLayout {
    /// The row under `y`, a window position, or the nearest one.
    fn row_at(&self, y: Pixels) -> usize {
        let row = ((y - self.bounds.top()) / self.line_height).max(0.) as usize;
        row.min(self.wrapped.rows.count() - 1)
    }

    /// The text offset closest to `position`, a window position.
    pub fn offset_at(&self, position: Point<Pixels>, scroll_x: Pixels) -> usize {
        let x = position.x - self.bounds.left() + scroll_x;
        self.wrapped.offset_at(self.row_at(position.y), x)
    }

    /// The document offset of the source character under `position`, a window position. `None`
    /// past the end of the text or over anchored text, such as an inlay hint.
    pub fn source_under(&self, position: Point<Pixels>, scroll_x: Pixels) -> Option<usize> {
        let x = position.x - self.bounds.left() + scroll_x;
        self.wrapped.source_under(self.row_at(position.y), x)
    }

    /// Which of the line's rows a document offset is drawn on.
    pub fn row_of(&self, offset: usize) -> usize {
        self.wrapped.position(offset).0
    }

    /// What the line shows, with its anchored text.
    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.wrapped.display.text
    }

    /// The window position of the top of a document offset, clamped to this line.
    pub fn position_of(&self, offset: usize, scroll_x: Pixels) -> Point<Pixels> {
        let (row, x) = self.wrapped.position(offset);
        point(
            self.bounds.left() + x - scroll_x,
            self.bounds.top() + self.line_height * row as f32,
        )
    }

    /// How tall one of its rows is.
    pub fn line_height(&self) -> Pixels {
        self.line_height
    }
}

pub(super) type Layouts = Rc<RefCell<Vec<LineLayout>>>;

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
        // Shape across paint-only boundaries but retain real font changes.
        for run in &mut runs {
            run.color = style.color;
            run.underline = None;
            run.strikethrough = None;
        }
        *shaped = text_system.layout_line(text, font_size, &runs, None);
    }
    shaped
}

/// How wide a space is in `style`.
fn space_width(style: &TextStyle, window: &Window) -> Pixels {
    let text_system = window.text_system();
    let font = text_system.resolve_font(&style.font());
    let size = style.font_size.to_pixels(window.rem_size());
    text_system
        .advance(font, size, ' ')
        .map_or(Pixels::ZERO, |advance| advance.width)
}

/// `display` shaped in `style` and laid out on rows, as a line element draws it, `width` wide with
/// `wrap`.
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
    /// Document bytes filled behind the text and the selection, each in its color.
    pub fills: Vec<(Range<usize>, Hsla)>,
    pub scroll_x: Pixels,
    /// Where its rows after the first start when it wraps, or `None` to keep it on one row that
    /// scrolls sideways.
    pub wrap: Option<WrapIndent>,
    pub interaction: Option<LineInteraction>,
}

pub(super) struct LineInteraction {
    pub line: usize,
    /// Selected document bytes on this line, and whether the selection continues past it.
    pub selection: Option<(Range<usize>, bool)>,
    /// Where the cursor is on this line, while the editor has focus.
    pub cursor: Option<usize>,
    /// Whether to scroll sideways so the cursor shows.
    pub autoscroll: Option<WeakEntity<Editor>>,
    pub layouts: Layouts,
}

/// A line shaped on one unbroken row, before it's broken into rows to fit its bounds.
pub(super) struct Shaped {
    shaped: ShapedLine,
    stops: Rc<[(usize, Pixels)]>,
    space: Pixels,
}

impl IntoElement for LineElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LineElement {
    type RequestLayoutState = Shaped;
    type PrepaintState = Option<WrappedLine>;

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
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let shaped = shape(&self.display, &style, window);
        let stops: Rc<[_]> = stops(&shaped).into();
        let space = space_width(&style, window);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout = match self.wrap {
            None => {
                style.size.height = line_height.into();
                window.request_layout(style, [], cx)
            }
            Some(indent) => {
                let text = self.display.text.clone();
                let stops = stops.clone();
                let unbroken = shaped.width;
                // As tall as the rows it breaks into at the width it gets.
                window.request_measured_layout(style, move |known, available, _, _| {
                    let width = known.width.or(match available.width {
                        AvailableSpace::Definite(width) => Some(width),
                        _ => None,
                    });
                    let rows =
                        width.map_or(1, |width| row_count(&text, &stops, indent, width, space));
                    size(width.unwrap_or(unbroken), line_height * rows as f32)
                })
            }
        };
        (
            layout,
            Shaped {
                shaped,
                stops,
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
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        Some(WrappedLine::new(
            self.display.clone(),
            shaped.shaped.clone(),
            shaped.stops.clone(),
            self.wrap.map(|indent| (indent, bounds.size.width)),
            shaped.space,
        ))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        wrapped: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(wrapped) = wrapped.take() else {
            return;
        };
        let colors = &cx.theme().colors;
        let (selected_color, cursor_color) = (colors.selection, colors.text_strong);
        let line_height = window.line_height();
        // Where `x` on `row` is in the window, from the line's left edge.
        let at = |row: usize, x: Pixels| {
            point(
                bounds.left() + x - self.scroll_x,
                bounds.top() + line_height * row as f32,
            )
        };
        let display_range = |bytes: &Range<usize>| {
            self.display.display_offset(bytes.start)..self.display.display_offset(bytes.end)
        };
        let paint_spans = |bytes: Range<usize>, color: Hsla, window: &mut Window| {
            for (row, span) in wrapped.spans(bytes) {
                window.paint_quad(fill(
                    Bounds::from_corners(
                        at(row, wrapped.x_on(row, span.start)),
                        at(row + 1, wrapped.x_on(row, span.end)),
                    ),
                    color,
                ));
            }
        };
        for (bytes, color) in &self.fills {
            paint_spans(display_range(bytes), *color, window);
        }
        if let Some((selected, past_end)) = self
            .interaction
            .as_ref()
            .and_then(|line| line.selection.as_ref())
        {
            paint_spans(display_range(selected), selected_color, window);
            if *past_end {
                let last = wrapped.rows.count() - 1;
                let end = at(last, wrapped.x_on(last, self.display.text.len()));
                let newline = NEWLINE_WIDTH.to_pixels(window.rem_size());
                window.paint_quad(fill(
                    Bounds::new(end, size(newline, line_height)),
                    selected_color,
                ));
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
        if let Some(cursor) = line.cursor {
            let (row, x) = wrapped.position(cursor);
            let cursor_at = at(row, x);
            window.paint_quad(fill(
                Bounds::new(cursor_at, size(CARET, line_height)),
                cursor_color,
            ));
            // A wrapped line never reaches past the edge, so it never scrolls sideways.
            if let Some(editor) = line.autoscroll.as_ref().filter(|_| self.wrap.is_none()) {
                self.scroll_to_show(editor, cursor_at.x, bounds, window, cx);
            }
        }
        line.layouts.borrow_mut().push(LineLayout {
            line: line.line,
            bounds,
            wrapped,
            line_height,
        });
    }
}

impl LineElement {
    /// Moves the text sideways when the cursor at `cursor_x` is outside `bounds`, from the next
    /// frame, since a change made while painting doesn't draw another.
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
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{FontStyle, TestAppContext};

    use super::*;
    use crate::editor::display_line::InlineText;

    /// Where `display` lands, laid out `width` wide with a hanging indent, or on one row.
    fn layout(display: Rc<DisplayLine>, width: Option<Pixels>, window: &Window) -> LineLayout {
        let wrap = width.map(|width| (WrapIndent::Hanging, width));
        LineLayout {
            line: 0,
            bounds: Bounds::default(),
            wrapped: wrapped_line(display, wrap, &window.text_style(), window),
            line_height: window.line_height(),
        }
    }

    #[gpui::test]
    fn clicking_an_inline_hint_or_the_source_after_it(cx: &mut TestAppContext) {
        cx.add_empty_window().update(|window, _| {
            let base = window.text_style().to_run(3);
            let mut hint_style = base.clone();
            hint_style.font.style = FontStyle::Italic;
            let hint = InlineText {
                anchor: 11,
                text: ": int".into(),
                style: hint_style,
            };
            let display = Rc::new(DisplayLine::compose(10, "a=b".into(), vec![base], &[hint]));
            let shaped = shape(&display, &window.text_style(), window);
            let inside_hint = point(shaped.x_for_index(3), Pixels::ZERO);
            let after_equals = point(shaped.x_for_index(7), Pixels::ZERO);
            let layout = layout(display, None, window);
            assert!(layout.position_of(11, Pixels::ZERO).x < inside_hint.x);
            assert_eq!(layout.offset_at(inside_hint, Pixels::ZERO), 11);
            assert_eq!(layout.offset_at(after_equals, Pixels::ZERO), 12);
            assert_eq!(layout.position_of(12, Pixels::ZERO), after_equals);
        });
    }

    #[gpui::test]
    fn a_wrapped_line_maps_each_row_to_its_own_bytes(cx: &mut TestAppContext) {
        cx.add_empty_window().update(|window, _| {
            let text = "    first second third";
            let base = window.text_style().to_run(text.len());
            let display = Rc::new(DisplayLine::compose(0, text.into(), vec![base], &[]));
            let shaped = shape(&display, &window.text_style(), window);
            // Wide enough for "first " and not for "second" after it.
            let width = shaped.x_for_index(text.find("second").unwrap() + 3);
            let layout = layout(display, Some(width), window);
            let line_height = layout.line_height();
            let second = text.find("second").unwrap();
            assert_eq!(layout.row_of(second - 1), 0);
            assert_eq!(layout.row_of(second), 1);
            let row_two = layout.position_of(second, Pixels::ZERO);
            assert_eq!(row_two.y, line_height);
            // Continuations hang past the line's own indentation.
            assert!(row_two.x > shaped.x_for_index(4));
            // A click past the end of the first row stays on it, short of the break.
            let past_first = point(width * 2., line_height / 2.);
            assert_eq!(layout.offset_at(past_first, Pixels::ZERO), second - 1);
            let on_second = point(row_two.x, line_height * 1.5);
            assert_eq!(layout.offset_at(on_second, Pixels::ZERO), second);
            assert_eq!(layout.source_under(on_second, Pixels::ZERO), Some(second));
        });
    }
}
