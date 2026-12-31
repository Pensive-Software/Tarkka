//! Measures how tall each row is and where it goes, wrapped as the editor wraps it.

use components::{DiffRow, FoldRow};
use gpui::{App, Bounds, Context, Pixels, TextStyle, Window};
use theme::{Density, Dp, WindowTheme, dp};

use super::{
    ReadingView, blocked,
    geometry::Geometry,
    lines::RowKind,
    step_bar,
    steps::{Band, Lengths, Steps},
    writing::Writing,
};
use crate::editor::{self, Wrap, code_style, line_rows};

/// The height of every row follows from these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Measured {
    pub width: Pixels,
    rem: Pixels,
    /// The display's scale. Every row is a whole number of the display's pixels tall.
    scale: f32,
    line_height: Dp,
    text_size: Dp,
    row_height: Dp,
    wrap: Option<Wrap>,
    /// The room before the line numbers for who last changed each line.
    blame: Dp,
}

/// Shapes only the lines that may not fit on one row.
struct Wrapping<'a> {
    wrap: Wrap,
    width: Pixels,
    /// How wide every plain character is, in the code font.
    column: Pixels,
    /// How wide a tab is at its widest, which is at the start of a line.
    tab: Pixels,
    style: TextStyle,
    window: &'a Window,
}

impl Wrapping<'_> {
    fn rows(&self, view: &ReadingView, file: usize, row: &editor::Row, cx: &App) -> usize {
        let Some(document) = &view.files[file].file.document else {
            return 1;
        };
        let document = document.read(cx);
        let widest = match row {
            editor::Row::Line { line, .. } => self.widest(document.text().line(*line).bytes()),
            editor::Row::Removed { line, .. } => self.widest(document.base_line(*line).bytes()),
            _ => return 1,
        };
        // The wrap keeps one column free at the edge.
        if widest.is_some_and(|widest| widest + self.column <= self.width) {
            return 1;
        }
        let wrap = (self.wrap, self.width);
        line_rows(document, row, wrap, &self.style, self.window)
    }

    /// `None` when only shaping the line can tell.
    fn widest(&self, bytes: impl Iterator<Item = u8>) -> Option<Pixels> {
        let (mut columns, mut tabs) = (0, 0);
        for byte in bytes {
            match byte {
                b'\t' => tabs += 1,
                _ if is_plain(byte) => columns += 1,
                _ => return None,
            }
        }
        Some(self.column * columns as f32 + self.tab * tabs as f32)
    }
}

/// Whether a byte is a character as wide as every other in a code font.
fn is_plain(byte: u8) -> bool {
    byte.is_ascii_graphic() || matches!(byte, b' ' | b'\n' | b'\r')
}

/// Under this much of the page, words around it give way to its names and code, as in the smallest
/// window with a panel open.
const NARROW: Dp = dp(440.);
/// Under this much, a title's buttons take the place of what the list of files says too, and the
/// list makes room for the page.
pub(super) const TIGHT: Dp = dp(300.);

pub(super) fn header_height(density: &Density) -> Dp {
    density.row_height + dp(8.)
}

impl ReadingView {
    /// `None` until the page has been painted.
    pub(super) fn measurements(&self, window: &Window, cx: &App) -> Option<Measured> {
        let density = window.density(cx);
        Some(Measured {
            width: self.bounds.get()?.size.width,
            rem: window.rem_size(),
            scale: window.scale_factor(),
            line_height: density.code.line_height,
            text_size: density.code.size,
            row_height: density.row_height,
            wrap: Wrap::of(settings::Scope::Everywhere, cx),
            blame: self.blame_width(cx),
        })
    }

    /// Does nothing when nothing that changes the rows' heights has changed.
    pub(super) fn measure(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(measured) = self.measurements(window, cx) else {
            return;
        };
        let Measured { width, rem, .. } = measured;
        let density = window.density(cx);
        if self.measured == Some(measured) {
            return;
        }
        // The row at the top stays there when lines wrap differently, unless rows were added.
        let rows = self.geometry.rows();
        let same_rows = rows == self.lines.rows.len();
        let held = self.held.take().or_else(|| {
            let (row, _) = self.row_at_top().filter(|_| same_rows)?;
            Some((row, self.geometry.top(row)))
        });
        let style = code_style(window, cx);
        let text_system = window.text_system();
        let size = density.code.size.to_pixels(rem);
        let font = text_system.resolve_font(&style.font());
        let column = text_system
            .advance(font, size, ' ')
            .map_or(Pixels::ZERO, |advance| advance.width);
        let tab = text_system
            .layout_line("\t", size, &[style.to_run(1)], None)
            .width;
        let wrapping = measured.wrap.map(|wrap| Wrapping {
            wrap,
            width: width - (measured.blame + DiffRow::CONTENT_START).to_pixels(rem),
            column,
            tab,
            style,
            window,
        });
        let header = header_height(density).to_pixels(rem);
        let fold = FoldRow::height(density).to_pixels(rem);
        let blocked =
            blocked::height(density, self.is_under(blocked::ONE_LINE, window)).to_pixels(rem);
        let heights = self.lines.rows.iter().map(|row| match &row.kind {
            RowKind::Header => header,
            RowKind::Note(why) if why.blocks() => blocked,
            RowKind::Note(_) => density.code.height_of_lines(1, window),
            RowKind::Comment(id) => {
                let comment = self.comments.get(*id);
                comment.map_or(Pixels::ZERO, |comment| comment.state.height())
            }
            RowKind::Writing => (self.writing.as_ref()).map_or(Pixels::ZERO, Writing::height),
            RowKind::Code(editor::Row::Fold { .. }) => fold,
            RowKind::Code(code) => {
                let rows = wrapping
                    .as_ref()
                    .map_or(1, |wrapping| wrapping.rows(self, row.file, code, cx));
                density.code.height_of_lines(rows, window)
            }
        });
        self.geometry =
            Geometry::under(self.overview_height().unwrap_or_default(), heights, window);
        self.measured = Some(measured);
        if let Some((row, was)) = held {
            self.scroll.shift(was - self.geometry.top(row));
        }
    }

    /// How far past that row the page is too. `None` over the first, where the overview is.
    pub(super) fn row_at_top(&self) -> Option<(usize, Pixels)> {
        let row = (self.geometry.rows() > 0).then(|| self.geometry.row_at(self.scroll_top()))?;
        let past = self.scroll_top() - self.geometry.top(row);
        (past >= Pixels::ZERO).then_some((row, past))
    }

    pub(super) fn is_narrow(&self, window: &Window) -> bool {
        self.is_under(NARROW, window)
    }

    pub(super) fn is_tight(&self, window: &Window) -> bool {
        self.is_under(TIGHT, window)
    }

    pub(super) fn is_under(&self, width: Dp, window: &Window) -> bool {
        let bounds = self.bounds.get();
        bounds.is_some_and(|bounds| bounds.size.width < width.to_pixels(window.rem_size()))
    }

    /// Measures the page again if it changed since the last frame, so a key pressed before the next
    /// one goes by where the rows are now. False before the page was first laid out.
    pub(super) fn is_measured(&mut self, window: &Window, cx: &Context<Self>) -> bool {
        self.measure(window, cx);
        self.measured.is_some()
    }

    /// True once the page has been laid out with every row, so it can scroll to any of them.
    pub(super) fn scroll_ready(&self) -> bool {
        let fits = |bounds: Bounds<Pixels>| self.page_height(bounds) <= bounds.size.height;
        let scrolls = self.scroll.handle().max_offset().y > Pixels::ZERO;
        self.measured.is_some() && (scrolls || self.bounds.get().is_some_and(fits))
    }

    /// `bounds` are the page's on screen. Leaves room under the last file for its first change to
    /// land where the others do.
    pub(super) fn page_height(&self, bounds: Bounds<Pixels>) -> Pixels {
        self.geometry.height() + bounds.size.height * 0.75
    }

    pub(super) fn steps(&self, window: &Window, cx: &App) -> Steps<'_> {
        let density = window.density(cx);
        Steps {
            lines: &self.lines,
            geometry: &self.geometry,
            lengths: Lengths::new(header_height(density), density, window),
        }
    }

    /// `None` until the page is laid out.
    pub(super) fn band(&self, window: &Window, cx: &App) -> Option<Band> {
        self.band_at(self.scroll_top(), window, cx)
    }

    /// Goes by where a glide is taking the page, so steps in a row each go on from the last.
    pub(super) fn band_ahead(&self, window: &Window, cx: &App) -> Option<Band> {
        self.band_at(-self.scroll.headed(), window, cx)
    }

    fn band_at(&self, scroll: Pixels, window: &Window, cx: &App) -> Option<Band> {
        let height = self.bounds.get()?.size.height;
        self.measured?;
        let rem = window.rem_size();
        let density = window.density(cx);
        let bar = step_bar::room(density);
        Some(Band {
            scroll,
            top: scroll + header_height(density).to_pixels(rem),
            bottom: scroll + height - bar.to_pixels(rem),
        })
    }
}
