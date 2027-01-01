//! Images that start a line in markdown: small ones in a row with the words after them, as badges are,
//! and larger ones each on a line of their own.

use std::ops::Range;

use gpui::{AnyElement, App, ElementId, FontWeight, Pixels, Window, div, prelude::*};
use markdown::{Align, Image, Text};
use theme::{Dp, dp};

use super::{
    Drawing, GAP,
    image::{self, Drawn, SMALL},
    table::NARROW_IMAGE,
};
use crate::{
    child_id,
    prose::{Prose, styled_width},
};

const BETWEEN: Dp = dp(6.);
/// How narrow words may get beside images before they go under them.
const NARROW_WORDS: Dp = dp(160.);

/// Images that start a line, and what's with them.
pub(super) struct Row<'a> {
    pub images: &'a [Image],
    pub words: &'a Text,
    /// How heavy the text is, if that's not the usual.
    pub weight: Option<FontWeight>,
    pub align: Align,
}

/// The images that fit side by side.
struct Line {
    images: Range<usize>,
    /// How large they are together.
    drawn: Drawn,
}

impl Drawing<'_> {
    pub(super) fn images(
        &self,
        row: Row,
        id: ElementId,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let rem = window.rem_size();
        let source = self.look.images.as_ref();
        let text = self.text.line_height.to_pixels(rem);
        let sizes = row
            .images
            .iter()
            .map(|it| image::drawn_size(it, source, row.weight, width, window, cx));
        let sizes: Vec<_> = sizes.collect();
        let mut lines = lines(&sizes, width, rem);
        let words = styled_width(row.words, self.text, row.weight, window, cx);
        if !row.words.is_empty() {
            let least = BETWEEN.to_pixels(rem) + words.min(NARROW_WORDS.to_pixels(rem));
            let last = lines.last();
            if last.is_none_or(|last| last.drawn.large || !fits(last.drawn.width + least, width)) {
                lines.push(Line {
                    images: sizes.len()..sizes.len(),
                    drawn: Drawn::default(),
                });
            }
        }
        let count = lines.len();
        let lines = lines.into_iter().enumerate().map(|(at, line)| {
            let height = line.drawn.height.max(text);
            let images = line.images.map(|index| {
                let id = child_id(&id, index.to_string());
                image::draw(id, &row.images[index], source, width, window, cx)
                    .mt((height - sizes[index].height) / 2.)
            });
            let images: Vec<_> = images.collect();
            let words = (at + 1 == count && !row.words.is_empty()).then(|| {
                div()
                    .flex_1()
                    .min_w_0()
                    // A pixel to spare, since layout may round it down.
                    .max_w(words.ceil() + dp(1.).to_pixels(rem))
                    // Their first line is in the middle of the line, as the images are.
                    .pt((height - text) / 2.)
                    .child(Prose::new(child_id(&id, "words"), row.words.clone()))
            });
            div()
                .flex()
                .w_full()
                .gap_x(BETWEEN)
                .map(|line| match row.align {
                    Align::Start => line.justify_start(),
                    Align::Center => line.justify_center(),
                    Align::End => line.justify_end(),
                })
                .children(images)
                .children(words)
        });
        let lines: Vec<_> = lines.collect();
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(GAP)
            .children(lines)
            .into_any_element()
    }

    /// How wide they'd be in a table `room` wide, and how wide they may get once they load.
    pub(super) fn images_width(
        &self,
        images: &[Image],
        words: &Text,
        weight: Option<FontWeight>,
        room: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> (Pixels, Pixels) {
        let source = self.look.images.as_ref();
        let rem = window.rem_size();
        let words = styled_width(words, self.text, weight, window, cx);
        let (mut wanted, mut most) = (Widest::default(), Widest::default());
        for it in images {
            // The most must be the same before and after one loads, so for that only what it's given
            // tells. One that's given this much width is rarely a badge.
            let given = it
                .width
                .is_some_and(|width| dp(width as f32) >= NARROW_IMAGE)
                || it.height.is_some_and(|height| dp(height as f32) > SMALL);
            let large = given || image::is_large(it, source, room, window, cx);
            let width = image::wanted_width(it, source, weight, room, window, cx);
            wanted.add(width, large, rem);
            most.add(image::most_width(it, room, window), given, rem);
        }
        wanted.add(words, false, rem);
        most.add(words, false, rem);
        (wanted.widest, most.widest)
    }
}

/// Breaks images of `sizes` into lines that fit in `room`.
fn lines(sizes: &[Drawn], room: Pixels, rem: Pixels) -> Vec<Line> {
    let between = BETWEEN.to_pixels(rem);
    let mut lines: Vec<Line> = Vec::new();
    for (index, &drawn) in sizes.iter().enumerate() {
        if let Some(Line {
            images,
            drawn: line,
        }) = lines.last_mut()
            && !line.large
            && !drawn.large
            && fits(line.width + between + drawn.width, room)
        {
            images.end += 1;
            line.width += between + drawn.width;
            line.height = line.height.max(drawn.height);
        } else {
            lines.push(Line {
                images: index..index + 1,
                drawn,
            });
        }
    }
    lines
}

/// Whether `width` fits in `room`. The same widths added in another order can come out a bit wider.
fn fits(width: Pixels, room: Pixels) -> bool {
    width <= room * 1.0001
}

/// The widest of the lines that parts make when nothing wraps.
#[derive(Default)]
struct Widest {
    line: Pixels,
    widest: Pixels,
}

impl Widest {
    fn add(&mut self, width: Pixels, large: bool, rem: Pixels) {
        if large {
            self.line = Pixels::ZERO;
            self.widest = self.widest.max(width);
        } else if width > Pixels::ZERO {
            if self.line > Pixels::ZERO {
                self.line += BETWEEN.to_pixels(rem);
            }
            self.line += width;
            self.widest = self.widest.max(self.line);
        }
    }
}
