//! Paints a terminal's screen as a grid of cells in the colors its program picked, and fits the
//! grid to the space it gets.

use gpui::{
    App, BorderStyle, Bounds, Entity, Font, FontFeatures, FontStyle, FontWeight, Hsla, IntoElement,
    Pixels, ShapedLine, Styled, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, outline,
    point, size,
};
use model::{GridSize, Terminal, TerminalStatus, vt100};
use theme::{ActiveTheme, HAIRLINE, ThemeColors, faded, program_color};

/// How strongly dim text shows, against its color.
const DIM: f32 = 0.6;

/// How the grid draws the cursor while the program runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CursorShape {
    /// While the terminal has focus.
    Block,
    Outline,
    /// For a log, which takes no typing.
    Hidden,
}

/// The screen of `terminal`, filling its parent. While its shell runs, the grid follows the space
/// it gets.
pub(super) fn grid(terminal: Entity<Terminal>, cursor: CursorShape) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| layout(&terminal, bounds, cursor, window, cx),
        |_, painted, window, cx| paint(painted, window, cx),
    )
    .size_full()
}

/// A run of cells shaped as one line, each glyph as wide as its cells.
struct Segment {
    origin: gpui::Point<Pixels>,
    line: ShapedLine,
}

struct Painted {
    segments: Vec<Segment>,
    line_height: Pixels,
    cursor: Option<Cursor>,
}

struct Cursor {
    bounds: Bounds<Pixels>,
    /// A block while the terminal has focus, and an outline otherwise.
    block: bool,
    /// The character under a block cursor, shaped in the window's color so it shows on the block.
    under: Option<ShapedLine>,
}

fn layout(
    terminal: &Entity<Terminal>,
    bounds: Bounds<Pixels>,
    cursor_shape: CursorShape,
    window: &mut Window,
    cx: &mut App,
) -> Painted {
    let style = window.text_style();
    // A terminal shows each character in its own cell, so `==` stays two characters.
    let font = Font {
        features: FontFeatures::disable_ligatures(),
        ..style.font()
    };
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = window.line_height();
    let text_system = window.text_system().clone();
    let cell_width = text_system
        .advance(text_system.resolve_font(&font), font_size, 'm')
        .map_or(font_size * 0.6, |advance| advance.width);
    let cell = size(cell_width, line_height);
    let running = matches!(
        terminal.read(cx).status(),
        TerminalStatus::Starting | TerminalStatus::Running
    );
    // An ended shell keeps the screen it ended on.
    if running {
        let fits = fitting(bounds, cell);
        terminal.update(cx, |terminal, cx| terminal.resize(fits, cx));
    }
    let colors = &cx.theme().colors;
    let terminal = terminal.read(cx);
    let screen = terminal.screen();
    let (rows, cols) = screen.size();
    let (rows, cols) = (rows.get(), cols.get());
    let at = |row: u16, col: u16| {
        point(
            bounds.left() + cell.width * f32::from(col),
            bounds.top() + cell.height * f32::from(row),
        )
    };
    let shape = |text: String, runs: &[TextRun], cells: u16| {
        let force_width = Some(cell.width * f32::from(cells));
        text_system.shape_line(text.into(), font_size, runs, force_width)
    };
    let mut segments = Vec::new();
    for row in 0..rows {
        // The column a segment starts at, its text and how each part looks.
        let mut pending: Option<(u16, String, Vec<TextRun>)> = None;
        let finish = |(col, text, runs): (u16, String, Vec<TextRun>)| Segment {
            origin: at(row, col),
            line: shape(text, &runs, 1),
        };
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let text = match cell.contents() {
                "" => " ",
                text => text,
            };
            let run = run(cell, text.len(), &font, colors);
            if cell.is_wide() {
                // Two cells wide, so it can't share the glyph width of the cells around it.
                segments.extend(pending.take().map(finish));
                segments.push(Segment {
                    origin: at(row, col),
                    line: shape(text.to_owned(), &[run], 2),
                });
                continue;
            }
            let (_, line, runs) = pending.get_or_insert_with(|| (col, String::new(), Vec::new()));
            line.push_str(text);
            match runs.last_mut() {
                Some(last) if same_look(last, &run) => last.len += run.len,
                _ => runs.push(run),
            }
        }
        segments.extend(pending.take().map(finish));
    }
    let at_newest = screen.scrollback() == 0;
    let shows_cursor =
        running && cursor_shape != CursorShape::Hidden && !screen.hide_cursor() && at_newest;
    let focused = cursor_shape == CursorShape::Block;
    let cursor = shows_cursor.then(|| {
        let (row, col) = screen.cursor_position();
        let wide = screen.cell(row, col).is_some_and(vt100::Cell::is_wide);
        let width = cell.width * if wide { 2. } else { 1. };
        let under = focused
            .then(|| screen.cell(row, col))
            .flatten()
            .filter(|cell| cell.has_contents())
            .map(|cell| {
                let text = cell.contents().to_owned();
                let mut run = run(cell, text.len(), &font, colors);
                run.color = colors.surface_app;
                run.background_color = None;
                shape(text, &[run], if wide { 2 } else { 1 })
            });
        Cursor {
            bounds: Bounds::new(at(row, col), size(width, cell.height)),
            block: focused,
            under,
        }
    });
    Painted {
        segments,
        line_height,
        cursor,
    }
}

fn paint(painted: Painted, window: &mut Window, cx: &mut App) {
    let line_height = painted.line_height;
    for segment in &painted.segments {
        let line = &segment.line;
        line.paint_background(
            segment.origin,
            line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        )
        .ok();
    }
    for segment in &painted.segments {
        let line = &segment.line;
        line.paint(
            segment.origin,
            line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        )
        .ok();
    }
    let Some(cursor) = painted.cursor else {
        return;
    };
    let colors = &cx.theme().colors;
    if !cursor.block {
        let edge = outline(cursor.bounds, colors.text_muted, BorderStyle::Solid);
        window.paint_quad(edge);
        return;
    }
    window.paint_quad(fill(cursor.bounds, colors.text_strong));
    if let Some(under) = cursor.under {
        let origin = cursor.bounds.origin;
        under
            .paint(origin, line_height, TextAlign::Left, None, window, cx)
            .ok();
    }
}

/// The rows and columns of `cell` that fit in `bounds`, at least one of each.
fn fitting(bounds: Bounds<Pixels>, cell: gpui::Size<Pixels>) -> GridSize {
    let count =
        |space: Pixels, step: Pixels| (space / step).floor().clamp(1., f32::from(u16::MAX)) as u16;
    GridSize {
        rows: count(bounds.size.height, cell.height),
        cols: count(bounds.size.width, cell.width),
    }
}

/// How `cell`'s `len` bytes look.
fn run(cell: &vt100::Cell, len: usize, font: &Font, colors: &ThemeColors) -> TextRun {
    let mut foreground = color(cell.fgcolor(), colors).unwrap_or(colors.text);
    let mut background = color(cell.bgcolor(), colors);
    if cell.inverse() {
        (foreground, background) = (background.unwrap_or(colors.surface_app), Some(foreground));
    }
    if cell.dim() {
        foreground = faded(foreground, DIM);
    }
    let mut font = font.clone();
    if cell.bold() {
        font.weight = FontWeight::BOLD;
    }
    if cell.italic() {
        font.style = FontStyle::Italic;
    }
    TextRun {
        len,
        font,
        color: foreground,
        background_color: background,
        underline: cell.underline().then_some(UnderlineStyle {
            thickness: HAIRLINE,
            color: Some(foreground),
            wavy: false,
        }),
        strikethrough: None,
    }
}

fn same_look(a: &TextRun, b: &TextRun) -> bool {
    a.font == b.font
        && a.color == b.color
        && a.background_color == b.background_color
        && a.underline == b.underline
}

/// None for the terminal's default color, which the view's own colors stand for.
fn color(color: vt100::Color, colors: &ThemeColors) -> Option<Hsla> {
    match color {
        vt100::Color::Default => None,
        vt100::Color::Idx(index) => Some(colors.ansi(index)),
        vt100::Color::Rgb(red, green, blue) => Some(program_color(red, green, blue)),
    }
}
