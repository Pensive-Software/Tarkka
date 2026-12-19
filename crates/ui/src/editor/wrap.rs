//! Soft wrap: its settings and the editor following them, where a line breaks into rows, and where
//! each of its bytes lands on them.

use std::{ops::Range, rc::Rc};

use gpui::{App, LineLayout, Pixels, Refineable, ShapedLine, TextStyleRefinement, Window};
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Scope, Setting, Settings};
use theme::ActiveTheme;

use super::{CATEGORY, Editor, display_line::DisplayLine, line, render};
use crate::text_editing::movement;

/// How many columns past its line's indentation a hanging continuation row starts.
const HANG: f32 = 4.;

/// How many columns a row keeps free at its right edge, so its text never meets the pane's.
const MARGIN: f32 = 1.;

/// Where the rows after a wrapped line's first start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WrapIndent {
    /// Past the line's indentation, so they never line up with the next line.
    Hanging,
    /// At the line's indentation.
    Indent,
    /// At the left edge.
    Edge,
}

/// What the line number column shows beside the rows after a wrapped line's first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WrapGutter {
    Blank,
    Mark,
}

pub(crate) static SOFT_WRAP: Setting<bool> = Setting {
    key: "editor.soft_wrap",
    name: "Soft wrap",
    description: "Breaks a line that's wider than the editor onto more rows, so nothing hides past \
                  its right edge",
    default: true,
    control: Control::Toggle,
};

pub(crate) static WRAP_INDENT: Setting<WrapIndent> = Setting {
    key: "editor.wrap_indent",
    name: "Continuation indent",
    description: "Where the rows after a wrapped line's first start",
    default: WrapIndent::Hanging,
    control: Control::Segmented(|_, _| {
        vec![
            Choice::new(WrapIndent::Hanging, "Indent + 4"),
            Choice::new(WrapIndent::Indent, "Indent"),
            Choice::new(WrapIndent::Edge, "Column 0"),
        ]
    }),
};

pub(crate) static WRAP_GUTTER: Setting<WrapGutter> = Setting {
    key: "editor.wrap_gutter",
    name: "Continuation gutter",
    description: "What the line numbers show beside the rows after a wrapped line's first",
    default: WrapGutter::Blank,
    control: Control::Segmented(|_, _| {
        vec![
            Choice::new(WrapGutter::Blank, "Blank"),
            Choice::new(WrapGutter::Mark, "Mark"),
        ]
    }),
};

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 3] = [&SOFT_WRAP, &WRAP_INDENT, &WRAP_GUTTER];
    Settings::declare(Page::new(&CATEGORY, "Display"), settings, cx);
}

/// How the editor wraps its lines, as its settings say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wrap {
    pub indent: WrapIndent,
    /// Whether a continuation row is marked in the gutter.
    pub marks: bool,
}

impl Wrap {
    /// How lines wrap in `scope`, or `None` when they don't.
    pub fn of(scope: Scope, cx: &App) -> Option<Self> {
        SOFT_WRAP.get_in(scope, cx).then(|| Self {
            indent: WRAP_INDENT.get_in(scope, cx),
            marks: WRAP_GUTTER.get_in(scope, cx) == WrapGutter::Mark,
        })
    }
}

impl Editor {
    /// Takes up a change to the wrap settings, which changes every line's height.
    pub(super) fn follow_wrap(&mut self, cx: &App) {
        let wrap = Wrap::of(self.scope, cx);
        if wrap != self.wrap {
            self.wrap = wrap;
            self.scroll_x = Pixels::ZERO;
            self.list.remeasure();
        }
    }

    /// Where the rows after a wrapped line's first start, while lines wrap.
    pub(super) fn wrap_indent(&self) -> Option<WrapIndent> {
        self.wrap.map(|wrap| wrap.indent)
    }

    /// Whether the gutter marks the rows after a wrapped line's first.
    pub(super) fn marks_rows(&self) -> bool {
        self.wrap.is_some_and(|wrap| wrap.marks)
    }

    /// Line `line` of the text, laid out on rows as the editor draws it while lines wrap. `None`
    /// while they don't, or before the editor has drawn a line to take the width from. Every run
    /// of a drawn line has the same font, so one run of it shapes the line as it's drawn.
    pub(super) fn wrapped(&self, line: usize, window: &Window, cx: &App) -> Option<WrappedLine> {
        let wrap = self.wrap?;
        let width = self.layouts.borrow().first()?.bounds.size.width;
        let document = self.document.as_ref()?.read(cx);
        let theme = cx.theme();
        let code = cx.density().code;
        let mut style = window.text_style();
        style.refine(&TextStyleRefinement {
            font_family: Some(theme.fonts.code.clone()),
            font_size: Some(code.size.into()),
            font_weight: Some(code.weight),
            line_height: Some(code.line_height.into()),
            ..TextStyleRefinement::default()
        });
        let (start, text) = movement::line(document.text(), line);
        let base = style.to_run(text.len());
        let hints = render::hints(
            document,
            &self.syntax_viewport,
            start,
            &text,
            &base,
            &theme.colors,
        );
        let display = DisplayLine::compose(start, text, vec![base], &hints);
        Some(line::wrapped_line(
            display.into(),
            Some((wrap.indent, width)),
            &style,
            window,
        ))
    }
}

/// Where a line's rows after the first start, in display bytes, and how far in they start.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Rows {
    breaks: Vec<usize>,
    indent: Pixels,
}

impl Rows {
    pub fn count(&self) -> usize {
        self.breaks.len() + 1
    }

    /// The row display byte `index` is on. A break's byte starts the row below it.
    pub fn row_of(&self, index: usize) -> usize {
        self.breaks.partition_point(|&start| start <= index)
    }

    /// The display bytes on `row`, of a line `len` bytes long.
    pub fn range(&self, row: usize, len: usize) -> Range<usize> {
        let start = row.checked_sub(1).map_or(0, |before| self.breaks[before]);
        start..self.breaks.get(row).copied().unwrap_or(len)
    }

    /// How far right of the line's left edge `row` starts.
    pub fn indent(&self, row: usize) -> Pixels {
        if row == 0 { Pixels::ZERO } else { self.indent }
    }
}

/// Where each glyph of `line` starts, by byte and x, then where the line ends.
pub(super) fn stops(line: &LineLayout) -> Vec<(usize, Pixels)> {
    let glyphs = line.runs.iter().flat_map(|run| run.glyphs.iter());
    let mut stops: Vec<_> = glyphs
        .map(|glyph| (glyph.index, glyph.position.x))
        .collect();
    stops.sort_by_key(|(index, _)| *index);
    stops.dedup_by_key(|(index, _)| *index);
    stops.push((line.len, line.width));
    stops
}

/// Where `text` breaks into rows `width` wide, given each glyph's `stops` on one unbroken row.
/// A row breaks after the last run of spaces that starts on it, past the line's indentation, so
/// the spaces hang past the edge. A word too long for a whole row breaks where the row ends. The
/// rows after the first are `indent` narrower.
pub(super) fn breaks(
    text: &str,
    stops: &[(usize, Pixels)],
    width: Pixels,
    indent: Pixels,
) -> Vec<usize> {
    let mut breaks = Vec::new();
    if width <= Pixels::ZERO {
        return breaks;
    }
    let lead = text.len() - text.trim_start_matches([' ', '\t']).len();
    let mut at = 0;
    let mut room = width;
    while at + 1 < stops.len() {
        let (start, origin) = stops[at];
        // The row takes one glyph at least, and as many more as fit.
        let mut fits = at + 1;
        while stops
            .get(fits + 1)
            .is_some_and(|&(_, x)| x - origin <= room)
        {
            fits += 1;
        }
        if fits + 1 == stops.len() {
            break;
        }
        let end = stops[fits].0;
        let space = text[start..]
            .char_indices()
            .map(|(offset, c)| (start + offset, c))
            .take_while(|&(offset, _)| offset <= end)
            .filter(|&(offset, c)| (c == ' ' || c == '\t') && offset >= lead.max(1))
            .last()
            .map(|(offset, _)| offset);
        let next = match space {
            Some(space) => {
                let after = &text[space..];
                space + after.len() - after.trim_start_matches([' ', '\t']).len()
            }
            None => end,
        };
        if next >= text.len() {
            break;
        }
        breaks.push(next);
        at = stops.partition_point(|&(index, _)| index < next);
        room = width - indent;
    }
    breaks
}

/// A line shaped onto one row and broken into rows: what maps between its bytes and where on its
/// rows they're drawn.
pub(super) struct WrappedLine {
    pub display: Rc<DisplayLine>,
    pub shaped: ShapedLine,
    stops: Rc<[(usize, Pixels)]>,
    pub rows: Rows,
}

impl WrappedLine {
    /// `shaped`, the shape of `display`, broken into rows `width` wide with `wrap`, or kept on one
    /// row without. `space` is how wide a space is.
    pub fn new(
        display: Rc<DisplayLine>,
        shaped: ShapedLine,
        stops: Rc<[(usize, Pixels)]>,
        wrap: Option<(WrapIndent, Pixels)>,
        space: Pixels,
    ) -> Self {
        let rows = wrap.map_or_else(Rows::default, |(indent, width)| {
            rows(&display.text, &stops, indent, width, space)
        });
        Self {
            display,
            shaped,
            stops,
            rows,
        }
    }

    /// The x of display byte `index` on one unbroken row.
    fn x_at(&self, index: usize) -> Pixels {
        let at = self.stops.partition_point(|&(stop, _)| stop < index);
        self.stops.get(at).map_or(self.shaped.width, |&(_, x)| x)
    }

    fn len(&self) -> usize {
        self.display.text.len()
    }

    /// The display bytes on `row`.
    pub fn row_range(&self, row: usize) -> Range<usize> {
        self.rows.range(row, self.len())
    }

    /// Where display byte `index` is drawn: its row, and how far right of the line's left edge.
    pub fn display_position(&self, index: usize) -> (usize, Pixels) {
        let row = self.rows.row_of(index);
        (row, self.x_on(row, index))
    }

    /// How far right of the line's left edge display byte `index` is drawn on `row`, which may
    /// be the row it ends.
    pub fn x_on(&self, row: usize, index: usize) -> Pixels {
        let start = self.row_range(row).start;
        self.rows.indent(row) + self.x_at(index) - self.x_at(start)
    }

    /// Where document byte `offset` is drawn, as [`Self::display_position`].
    pub fn position(&self, offset: usize) -> (usize, Pixels) {
        self.display_position(self.display.display_offset(offset))
    }

    /// The display byte on `row` closest to `x`, from the line's left edge. A row that continues
    /// on the next stops short of its break, which belongs to the row below.
    fn display_at(&self, row: usize, x: Pixels) -> usize {
        let range = self.row_range(row);
        let x = x - self.rows.indent(row) + self.x_at(range.start);
        let first = self.stops.partition_point(|&(stop, _)| stop < range.start);
        let last = self.stops.partition_point(|&(stop, _)| stop <= range.end);
        let mut stops = self.stops[first..last].iter();
        let mut closest = range.start;
        if let Some(&(index, mut before)) = stops.next() {
            closest = index;
            for &(index, at) in stops {
                if at - x > x - before {
                    break;
                }
                closest = index;
                before = at;
            }
        }
        if row + 1 < self.rows.count() && closest == range.end {
            let last = self.stops[..last]
                .iter()
                .rev()
                .find(|&&(stop, _)| stop < range.end);
            closest = last.map_or(range.start, |&(stop, _)| stop);
        }
        closest
    }

    /// The document byte on `row` closest to `x`, from the line's left edge.
    pub fn offset_at(&self, row: usize, x: Pixels) -> usize {
        self.display.source_offset(self.display_at(row, x))
    }

    /// The document byte of the source character under `x` on `row`. `None` past the row's text
    /// or over anchored text, such as an inlay hint.
    pub fn source_under(&self, row: usize, x: Pixels) -> Option<usize> {
        let range = self.row_range(row);
        let x = x - self.rows.indent(row) + self.x_at(range.start);
        if x < self.x_at(range.start) || x >= self.x_at(range.end) {
            return None;
        }
        let at = self.stops.partition_point(|&(_, stop)| stop <= x);
        let index = self.stops[at.saturating_sub(1)].0;
        self.display.source_at(index)
    }

    /// The document byte that ends `row` for the cursor: its last character's start on a row
    /// that continues, and the line's end on its last.
    pub fn row_end(&self, row: usize) -> usize {
        self.offset_at(row, self.rows.indent(row) + self.shaped.width)
    }

    /// The parts of `bytes`, in display bytes, that fall on each row, with their rows.
    pub fn spans(&self, bytes: Range<usize>) -> impl Iterator<Item = (usize, Range<usize>)> {
        let len = self.len();
        (0..self.rows.count()).filter_map(move |row| {
            let range = self.rows.range(row, len);
            let span = bytes.start.max(range.start)..bytes.end.min(range.end);
            (span.start < span.end).then_some((row, span))
        })
    }
}

/// The rows of `text`, `width` wide, given its glyphs' `stops` and how wide a space is.
fn rows(
    text: &str,
    stops: &[(usize, Pixels)],
    indent: WrapIndent,
    width: Pixels,
    space: Pixels,
) -> Rows {
    let lead = text.len() - text.trim_start_matches([' ', '\t']).len();
    let lead_x = stops
        .get(stops.partition_point(|&(index, _)| index < lead))
        .map_or(Pixels::ZERO, |&(_, x)| x);
    let indent = match indent {
        WrapIndent::Hanging => lead_x + space * HANG,
        WrapIndent::Indent => lead_x,
        WrapIndent::Edge => Pixels::ZERO,
    }
    // A continuation keeps half the width at least.
    .min(width / 2.);
    Rows {
        breaks: breaks(text, stops, width - space * MARGIN, indent),
        indent,
    }
}

/// How many rows `text` takes `width` wide, for measuring a line before it's painted.
pub(super) fn row_count(
    text: &str,
    stops: &[(usize, Pixels)],
    indent: WrapIndent,
    width: Pixels,
    space: Pixels,
) -> usize {
    rows(text, stops, indent, width, space).count()
}

#[cfg(test)]
mod tests {
    use crate::test_support::px;

    use super::*;

    /// A stop for every byte of `text`, as a font where each is 10 wide draws it.
    fn mono(text: &str) -> Vec<(usize, Pixels)> {
        (0..=text.len())
            .map(|index| (index, px(index as f32 * 10.)))
            .collect()
    }

    /// `text` as its rows, `columns` wide and with continuations `indent` columns narrower.
    fn wrapped(text: &str, columns: usize, indent: usize) -> Vec<&str> {
        let stops = mono(text);
        let breaks = breaks(
            text,
            &stops,
            px(columns as f32 * 10.),
            px(indent as f32 * 10.),
        );
        let rows = Rows {
            breaks,
            indent: Pixels::ZERO,
        };
        (0..rows.count())
            .map(|row| &text[rows.range(row, text.len())])
            .collect()
    }

    #[test]
    fn a_row_breaks_after_the_last_space_that_starts_on_it() {
        assert_eq!(wrapped("one two three", 9, 0), ["one two ", "three"]);
        // The space that ends a full row hangs past it.
        assert_eq!(wrapped("one two three", 7, 0), ["one two ", "three"]);
        assert_eq!(wrapped("a  b", 2, 0), ["a  ", "b"]);
    }

    #[test]
    fn a_word_longer_than_a_row_breaks_where_the_row_ends() {
        assert_eq!(wrapped("abcdefgh ij", 3, 0), ["abc", "def", "gh ", "ij"]);
    }

    #[test]
    fn the_indentation_is_never_a_place_to_break() {
        assert_eq!(wrapped("    abcdef", 6, 0), ["    ab", "cdef"]);
    }

    #[test]
    fn continuation_rows_are_narrower_by_the_indent() {
        assert_eq!(
            wrapped("aa bb cc dd ee", 6, 3),
            ["aa bb ", "cc ", "dd ", "ee"]
        );
    }

    #[test]
    fn a_line_that_fits_or_ends_in_spaces_stays_on_one_row() {
        assert_eq!(wrapped("short", 10, 0), ["short"]);
        assert_eq!(wrapped("fits     ", 5, 0), ["fits     "]);
        assert_eq!(wrapped("", 5, 0), [""]);
    }

    #[test]
    fn a_hanging_indent_starts_past_the_lines_own_but_keeps_half_the_row() {
        let text = "    let a = b;";
        let stops = mono(text);
        let hanging = |width: f32| rows(text, &stops, WrapIndent::Hanging, px(width), px(10.));
        assert_eq!(hanging(100.).indent, px(50.));
        assert_eq!(hanging(80.).indent, px(40.));
        let edge = rows(text, &stops, WrapIndent::Edge, px(100.), px(10.));
        assert_eq!(edge.indent, Pixels::ZERO);
    }

    #[test]
    fn a_row_keeps_a_space_free_at_its_right_edge() {
        let text = "aaaa bbbb";
        let stops = mono(text);
        let breaks = |width: f32| rows(text, &stops, WrapIndent::Edge, px(width), px(10.)).breaks;
        assert_eq!(breaks(100.), Vec::<usize>::new());
        assert_eq!(breaks(90.), [5]);
    }

    #[test]
    fn a_break_starts_the_row_below() {
        let rows = Rows {
            breaks: vec![4, 8],
            indent: px(20.),
        };
        assert_eq!(rows.count(), 3);
        assert_eq!(
            [3, 4, 7, 8, 12].map(|index| rows.row_of(index)),
            [0, 1, 1, 2, 2]
        );
        assert_eq!(rows.range(1, 12), 4..8);
        assert_eq!(rows.range(2, 12), 8..12);
        assert_eq!(rows.indent(0), Pixels::ZERO);
        assert_eq!(rows.indent(2), px(20.));
    }
}
