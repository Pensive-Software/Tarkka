//! Text with styles, code and links in it, which wraps or stays on one line.

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, CursorStyle, DispatchPhase, ElementId, FontStyle, FontWeight,
    HighlightStyle, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, SharedString, StrikethroughStyle, StyledText, TextAlign,
    TextLayout, Window, canvas, div, fill, point, prelude::*, size,
};
use markdown::{Link, Text};
use theme::{ActiveTheme, Dp, HAIRLINE, TextSize, Theme, Typeset, dp};

use crate::{Callback, child_id};

/// How far the box around code extends past the code on the left and on the right.
const CODE_X: Dp = dp(3.);
/// The space left between the box around code and the top and bottom of its line of text, so boxes on
/// two lines in a row don't touch.
const CODE_Y: Dp = dp(1.);
/// The space each side of code. It doesn't break, so a line never starts with the one after it.
const NARROW: char = '\u{202F}';

#[derive(IntoElement)]
pub(crate) struct Prose {
    id: ElementId,
    text: Text,
    on_one_line: bool,
    on_link: Option<Callback<String>>,
}

impl Prose {
    pub fn new(id: impl Into<ElementId>, text: Text) -> Self {
        Self {
            id: id.into(),
            text: spaced(text),
            on_one_line: false,
            on_link: None,
        }
    }

    /// Called with the address of a link that was clicked, which opens in the browser without this.
    pub fn on_link(mut self, handler: Option<Callback<String>>) -> Self {
        self.on_link = handler;
        self
    }

    /// Keeps it on one line, with links that only look like them.
    pub fn on_one_line(mut self) -> Self {
        self.on_one_line = true;
        self
    }
}

impl RenderOnce for Prose {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let text = SharedString::from(self.text.text.clone());
        let styled = styled(&self.text, theme);
        let layout = styled.layout().clone();
        let code: Vec<_> = (self.text.spans.iter())
            .filter(|span| span.style.code)
            .map(|span| span.range.clone())
            .collect();
        let addresses = self
            .text
            .spans
            .into_iter()
            .filter_map(|span| match span.link {
                Some(Link::Address(address)) if !self.on_one_line => Some((span.range, address)),
                _ => None,
            });
        let addresses: Vec<_> = addresses.collect();
        let links = (!addresses.is_empty()).then(|| {
            let id = child_id(&self.id, "pressed");
            let pressed = window.use_keyed_state(id, cx, |_, _| Rc::<Cell<_>>::default());
            let pressed = pressed.read(cx).clone();
            links(
                addresses,
                text.clone(),
                layout.clone(),
                pressed,
                self.on_link,
            )
        });
        let theme = cx.theme();
        let radius = cx.density().radius_sm.to_pixels(window.rem_size());
        let look = fill(Bounds::default(), theme.colors.surface_panel)
            .corner_radii(radius)
            .border_widths(HAIRLINE)
            .border_color(theme.colors.control_outline);
        let code = (!code.is_empty()).then(|| {
            canvas(
                |_, _, _| {},
                move |_, _, window, _| paint_code(&code, &text, &layout, &look, window),
            )
            .absolute()
            .inset_0()
        });
        div()
            .relative()
            .min_w_0()
            .when_else(
                self.on_one_line,
                |line| line.whitespace_nowrap(),
                |text| text.whitespace_normal(),
            )
            .children(code)
            .child(styled)
            .children(links)
    }
}

/// `text`, already [`spaced`], in the theme's fonts and colors, over what it inherits.
fn styled(text: &Text, theme: &Theme) -> StyledText {
    let colors = &theme.colors;
    let highlights = text.spans.iter().map(|span| {
        let style = span.style;
        let color = if span.link.is_some() {
            Some(colors.accent_fg)
        } else if style.code {
            Some(colors.text)
        } else if style.strong {
            Some(colors.text_strong)
        } else {
            style.struck.then_some(colors.text_muted)
        };
        let highlight = HighlightStyle {
            color,
            font_weight: style.strong.then_some(FontWeight::SEMIBOLD),
            font_style: style.emphasis.then_some(FontStyle::Italic),
            strikethrough: style.struck.then_some(StrikethroughStyle {
                thickness: HAIRLINE,
                color: None,
            }),
            ..HighlightStyle::default()
        };
        (span.range.clone(), highlight)
    });
    let code = text.spans.iter().filter(|span| span.style.code);
    // The code font would make the narrow spaces as wide as any other character.
    let families = code.flat_map(|span| {
        let Range { start, end } = span.range;
        let (narrow, fonts) = (NARROW.len_utf8(), &theme.fonts);
        [
            (start - narrow..start, fonts.ui.clone()),
            (start..end, fonts.code.clone()),
            (end..end + narrow, fonts.ui.clone()),
        ]
    });
    StyledText::new(text.text.clone())
        .with_highlights(highlights)
        .with_font_family_overrides(families)
}

/// `text` with a narrow space on each side of its code. The box around code is wider than the code, and
/// would cover the words beside it without that space.
fn spaced(text: Text) -> Text {
    if !text.spans.iter().any(|span| span.style.code) {
        return text;
    }
    let mut spaced = Text::default();
    let mut at = 0;
    for mut span in text.spans {
        spaced.text.push_str(&text.text[at..span.range.start]);
        at = span.range.end;
        if span.style.code {
            spaced.text.push(NARROW);
        }
        let start = spaced.text.len();
        spaced.text.push_str(&text.text[span.range]);
        span.range = start..spaced.text.len();
        if span.style.code {
            spaced.text.push(NARROW);
        }
        spaced.spans.push(span);
    }
    spaced.text.push_str(&text.text[at..]);
    spaced
}

/// How wide `text` is in `size` when nothing wraps, over `weight` in place of the size's own.
pub(crate) fn styled_width(
    text: &Text,
    size: TextSize,
    weight: Option<FontWeight>,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let theme = cx.theme();
    let line = div()
        .font_family(theme.fonts.ui.clone())
        .typeset(size)
        .when_some(weight, |line, weight| line.font_weight(weight))
        .whitespace_nowrap()
        .child(styled(&spaced(text.clone()), theme));
    let room = gpui::size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    line.into_any_element()
        .layout_as_root(room, window, cx)
        .width
}

/// Hands `address` to `on_link`, or opens it in the browser without one.
pub(crate) fn follow_link(
    address: String,
    on_link: Option<&Callback<String>>,
    window: &mut Window,
    cx: &mut App,
) {
    match on_link {
        Some(on_link) => on_link(address, window, cx),
        None => cx.open_url(&address),
    }
}

/// Where `range` of `text` was laid out: a box on each line it's on.
fn boxes(
    range: &Range<usize>,
    text: &str,
    layout: &TextLayout,
    align: TextAlign,
) -> Vec<Bounds<Pixels>> {
    let height = layout.line_height();
    let mut boxes = Vec::new();
    let mut start = range.start;
    // A line ends where the text breaks it, and then again wherever it wraps.
    for part in text[range.clone()].split_inclusive('\n') {
        let end = start + part.trim_end_matches('\n').len();
        let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let from = start;
        start += part.len();
        let (Some(line), Some(origin)) = (
            layout.line_layout_for_index(line_start),
            layout.position_for_index(line_start),
        ) else {
            continue;
        };
        let glyphs = &line.unwrapped_layout;
        let wraps = line.wrap_boundaries.iter().map(|wrap| {
            let glyph = &glyphs.runs[wrap.run_ix].glyphs[wrap.glyph_ix];
            line_start + glyph.index
        });
        let mut row_start = line_start;
        for (row, row_end) in wraps.chain([line_start + line.len()]).enumerate() {
            let covered = from.max(row_start)..end.min(row_end);
            if !covered.is_empty() {
                let x = |index: usize| glyphs.x_for_index(index - line_start);
                // The layout is from the left, and the text is only aligned as it's painted.
                let room = layout.bounds().size.width - (x(row_end) - x(row_start));
                let indent = match align {
                    TextAlign::Left => Pixels::ZERO,
                    TextAlign::Center => room / 2.,
                    TextAlign::Right => room,
                };
                let left = indent + x(covered.start) - x(row_start);
                boxes.push(Bounds::new(
                    origin + point(left, height * row as f32),
                    size(x(covered.end) - x(covered.start), height),
                ));
            }
            row_start = row_end;
        }
    }
    boxes
}

fn paint_code(
    code: &[Range<usize>],
    text: &str,
    layout: &TextLayout,
    look: &PaintQuad,
    window: &mut Window,
) {
    let rem = window.rem_size();
    let (x, y) = (CODE_X.to_pixels(rem), CODE_Y.to_pixels(rem));
    let align = window.text_style().text_align;
    for bounds in (code.iter()).flat_map(|range| boxes(range, text, layout, align)) {
        let bounds = Bounds::new(
            bounds.origin + point(-x, y),
            size(bounds.size.width + x * 2., bounds.size.height - y * 2.),
        );
        window.paint_quad(PaintQuad {
            bounds,
            ..look.clone()
        });
    }
}

/// A layer over the text that follows the link under the pointer when it's clicked, and
/// underlines it until then. It takes the click from whatever the text is on.
fn links(
    links: Vec<(Range<usize>, String)>,
    text: SharedString,
    layout: TextLayout,
    pressed: Rc<Cell<Option<usize>>>,
    on_link: Option<Callback<String>>,
) -> impl IntoElement {
    canvas(
        move |_, window, _| -> Vec<(usize, Hitbox, String)> {
            let align = window.text_style().text_align;
            let boxes = links
                .into_iter()
                .enumerate()
                .flat_map(|(index, (range, address))| {
                    let boxes = boxes(&range, &text, &layout, align).into_iter();
                    boxes.map(move |bounds| (index, bounds, address.clone()))
                });
            boxes
                .map(|(index, bounds, address)| {
                    let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                    (index, hitbox, address)
                })
                .collect()
        },
        move |_, links, window, cx| {
            let color = cx.theme().colors.accent_fg;
            let over = (links.iter())
                .find(|(_, hitbox, _)| hitbox.is_hovered(window))
                .map(|(index, ..)| *index);
            for (index, hitbox, _) in &links {
                window.set_cursor_style(CursorStyle::PointingHand, hitbox);
                if over == Some(*index) {
                    let bounds = hitbox.bounds;
                    let from_bottom = dp(3.).to_pixels(window.rem_size());
                    let left = point(bounds.left(), bounds.bottom() - from_bottom);
                    let line = size(bounds.size.width, HAIRLINE);
                    window.paint_quad(fill(Bounds::new(left, line), color));
                }
            }
            let view = window.current_view();
            let links = Rc::new(links);
            let under = move |window: &Window| {
                links
                    .iter()
                    .find(|(_, hitbox, _)| hitbox.is_hovered(window))
                    .map(|(index, _, address)| (*index, address.clone()))
            };
            window.on_mouse_event({
                let under = under.clone();
                move |_: &MouseMoveEvent, phase, window, cx| {
                    let now = under(window).map(|(index, _)| index);
                    if phase == DispatchPhase::Bubble && now != over {
                        cx.notify(view);
                    }
                }
            });
            window.on_mouse_event({
                let (under, pressed) = (under.clone(), pressed.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        pressed.set(under(window).map(|(index, _)| index));
                        if pressed.get().is_some() {
                            cx.stop_propagation();
                        }
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && let Some(pressed) = pressed.take()
                    && let Some((_, address)) = under(window).filter(|(index, _)| *index == pressed)
                {
                    cx.stop_propagation();
                    follow_link(address, on_link.as_ref(), window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests;
