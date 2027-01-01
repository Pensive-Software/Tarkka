//! Draws markdown that has been read: its headings, lists, quotes and the rest, one under
//! another.

mod code;
mod image;
mod images;
mod table;

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, ElementId, FontWeight, Hsla, Pixels, SharedString, Window, div, prelude::*,
};
use markdown::{Alert, Align, Block, Document, Item, Text};
use theme::{ActiveTheme, Density, Dp, HAIRLINE, IconSize, TextSize, ThemeColors, Typeset, dp};

pub use self::code::{CodeLook, Colored, SuggestedLine};
pub(crate) use self::image::loaded;
#[cfg(feature = "mocks")]
pub(crate) use self::image::mocks as image_mocks;
pub use self::image::{Found, Images, image_name, is_badge};
use self::images::Row;
use crate::{Callback, Icon, IconName, OnClick as _, child_id, prose::Prose};

/// Between blocks, and more above a heading.
const GAP: Dp = dp(8.);
const ABOVE_HEADING: Dp = dp(10.);
/// The bar down a quote's left, and the room between it and the text.
const BAR: Dp = dp(2.);
const QUOTE: Dp = dp(12.);
/// A list's marks, and the room between one and its text.
const MARK: Dp = dp(14.);
const MARK_GAP: Dp = dp(8.);
const ITEM_GAP: Dp = dp(2.);
/// How far in a section's content is, which is under its title.
const SECTION: Dp = dp(19.);

#[derive(IntoElement)]
pub struct MarkdownText {
    id: ElementId,
    document: Rc<Document>,
    blocks: Range<usize>,
    width: Pixels,
    look: Rc<[CodeLook]>,
    images: Option<Rc<dyn Images>>,
    turned: Vec<usize>,
    small: bool,
    small_images: bool,
    only_words: bool,
    before_image: usize,
    on_section: Option<Callback<usize>>,
    on_link: Option<Callback<String>>,
}

impl MarkdownText {
    /// `document` in a space `width` wide.
    pub fn new(id: impl Into<ElementId>, document: Rc<Document>, width: Pixels) -> Self {
        Self {
            id: id.into(),
            blocks: 0..document.blocks.len(),
            document,
            width,
            look: Rc::default(),
            images: None,
            turned: Vec::new(),
            small: false,
            small_images: false,
            only_words: false,
            before_image: usize::MAX,
            on_section: None,
            on_link: None,
        }
    }

    /// Only these of its blocks, for a list that draws the ones on screen.
    pub fn blocks(mut self, blocks: Range<usize>) -> Self {
        self.blocks = blocks;
        self
    }

    /// The colors and changed lines of each block of code, in the document's order.
    pub fn look(mut self, look: Rc<[CodeLook]>) -> Self {
        self.look = look;
        self
    }

    /// Where its images come from. Without this, each is a box that says what it shows.
    pub fn images(mut self, images: Option<Rc<dyn Images>>) -> Self {
        self.images = images;
        self
    }

    /// The sections that aren't as they started: open rather than closed, or closed rather than
    /// open.
    pub fn turned(mut self, sections: impl IntoIterator<Item = usize>) -> Self {
        self.turned = sections.into_iter().collect();
        self
    }

    /// Called with the section whose title was clicked.
    pub fn on_section(mut self, handler: Callback<usize>) -> Self {
        self.on_section = Some(handler);
        self
    }

    /// Called with the address of a link that was clicked, which opens in the browser without this.
    pub fn on_link(mut self, handler: Callback<String>) -> Self {
        self.on_link = Some(handler);
        self
    }

    /// Sets it in small text, with nothing larger or in a box, for a card with little room.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
}

impl MarkdownText {
    /// Shrinks its images, for a text that only shows its start.
    pub(crate) fn small_images(mut self) -> Self {
        self.small_images = true;
        self
    }

    /// Leaves its images out, to measure the rest.
    pub(crate) fn only_words(mut self) -> Self {
        self.only_words = true;
        self
    }

    /// Ends before its image with this index, to measure how far down that is.
    pub(crate) fn before_image(mut self, index: usize) -> Self {
        self.before_image = index;
        self
    }
}

impl RenderOnce for MarkdownText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = match self.small {
            true => cx.density().small,
            false => cx.density().body,
        };
        // Takes its text's style from here, since tables are measured before anything's laid out.
        let root = div()
            .w_full()
            .min_w_0()
            .font_family(cx.theme().fonts.ui.clone())
            .typeset(text)
            .whitespace_normal();
        let drawing = Drawing {
            look: &self,
            density: cx.density().clone(),
            colors: cx.theme().colors.clone(),
            text,
            images_left: Cell::new(Some(self.before_image)),
        };
        let id = self.id.clone();
        let blocks = &self.document.blocks[self.blocks.clone()];
        // What's between the first of them and the block before it, which another one draws.
        let above =
            (self.blocks.start > 0).then(|| blocks.first().map(|it| drawing.above(it, false)));
        root.children(above.flatten().map(|above| div().h(above)))
            .child(drawing.column(blocks, false, &id, self.width, window, cx))
    }
}

/// What every block is drawn with.
struct Drawing<'a> {
    look: &'a MarkdownText,
    density: Density,
    colors: ThemeColors,
    text: TextSize,
    /// How many images it goes past before it ends. `None` once it ended.
    images_left: Cell<Option<usize>>,
}

impl Drawing<'_> {
    /// Whether the text goes on past its next part, which may have an image.
    fn goes_on(&self, has_image: bool) -> bool {
        if has_image {
            let left = self.images_left.get();
            self.images_left
                .set(left.and_then(|left| left.checked_sub(1)));
        }
        self.images_left.get().is_some()
    }

    /// `blocks` one under another. In a list's item, a list goes right under the text it's with.
    fn column(
        &self,
        blocks: &[Block],
        in_item: bool,
        id: &ElementId,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let blocks = blocks.iter();
        let blocks = blocks.take_while(|block| self.goes_on(matches!(block, Block::Images(..))));
        let blocks = blocks.filter(|block| self.shows(block)).enumerate();
        let blocks = blocks.map(|(index, block)| {
            let id = child_id(id, index.to_string());
            let above = match block {
                _ if index == 0 => dp(0.),
                block => self.above(block, in_item),
            };
            div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .pt(above)
                .child(self.block(block, id, width, window, cx))
        });
        let blocks: Vec<_> = blocks.collect();
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .children(blocks)
            .into_any_element()
    }

    /// The room over `block` when another is above it.
    fn above(&self, block: &Block, in_item: bool) -> Dp {
        match block {
            Block::Heading(..) if !self.look.small => GAP + ABOVE_HEADING,
            Block::List { .. } if in_item => ITEM_GAP,
            _ => GAP,
        }
    }

    /// Text whose links go where the look says.
    fn prose(&self, id: impl Into<ElementId>, text: &Text) -> Prose {
        Prose::new(id, text.clone()).on_link(self.look.on_link.clone())
    }

    fn shows(&self, block: &Block) -> bool {
        match block {
            Block::Images(_, words) => !self.look.only_words || !words.is_empty(),
            _ => true,
        }
    }

    fn block(
        &self,
        block: &Block,
        id: ElementId,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match block {
            Block::Paragraph(text) => self.prose(id, text).into_any_element(),
            Block::Heading(level, text) => self.heading(*level, text, id),
            Block::List { first, items } => self.list(*first, items, id, width, window, cx),
            Block::Quote(blocks) => {
                let inside = self.inside(width, BAR + QUOTE, window);
                self.barred(self.colors.control_outline)
                    .text_color(self.colors.text_muted)
                    .child(self.column(blocks, false, &id, inside, window, cx))
                    .into_any_element()
            }
            Block::Alert(alert, blocks) => {
                let (title, icon, hue) = self.alert(*alert);
                let inside = self.inside(width, BAR + QUOTE, window);
                let title = div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hue)
                    .children(icon.map(|icon| Icon::new(icon).size(IconSize::Small).color(hue)))
                    .child(title);
                self.barred(hue)
                    .child(title)
                    .child(self.column(blocks, false, &id, inside, window, cx))
                    .into_any_element()
            }
            Block::Table(table) => self.table(table, id, width, window, cx),
            Block::Code(index) => self.code(*index, id, cx),
            Block::Section {
                index,
                summary,
                open,
                blocks,
            } => {
                // A small card has nowhere to keep which ones were opened.
                let open = self.look.small || *open != self.look.turned.contains(index);
                let inside = self.inside(width, SECTION, window);
                let content = open.then(|| {
                    div()
                        .pt_1p5()
                        .pl(SECTION)
                        .child(self.column(blocks, false, &id, inside, window, cx))
                });
                div()
                    .child(self.section_title(*index, summary, open, &id))
                    .children(content)
                    .into_any_element()
            }
            Block::Images(_, words) if self.look.only_words => {
                self.prose(id, words).into_any_element()
            }
            Block::Images(images, words) => {
                let row = Row {
                    images,
                    words,
                    weight: None,
                    align: Align::Start,
                };
                self.images(row, id, width, window, cx)
            }
            Block::Rule => div()
                .h(HAIRLINE)
                .w_full()
                .bg(self.colors.border)
                .into_any_element(),
        }
    }

    /// What's left of `width` beside something `taken` wide.
    fn inside(&self, width: Pixels, taken: Dp, window: &Window) -> Pixels {
        (width - taken.to_pixels(window.rem_size())).max(Pixels::ZERO)
    }

    fn heading(&self, level: u8, text: &Text, id: ElementId) -> AnyElement {
        let body = TextSize {
            weight: FontWeight::SEMIBOLD,
            ..self.text
        };
        let size = match level {
            1 if !self.look.small => self.density.heading,
            2 if !self.look.small => self.density.title,
            _ => body,
        };
        div()
            .typeset(size)
            .text_color(self.colors.text_strong)
            .child(self.prose(id, text))
            .into_any_element()
    }

    fn barred(&self, color: Hsla) -> gpui::Div {
        div()
            .w_full()
            .min_w_0()
            .pl(QUOTE)
            .border_l(BAR)
            .border_color(color)
    }

    fn alert(&self, alert: Alert) -> (&'static str, Option<IconName>, Hsla) {
        let colors = &self.colors;
        let danger = Some(IconName::TriangleAlert);
        match alert {
            Alert::Note => ("Note", None, colors.accent_fg),
            Alert::Tip => ("Tip", None, colors.diff_added),
            Alert::Important => ("Important", None, colors.accent_fg),
            Alert::Warning => ("Warning", danger, colors.diff_modified),
            Alert::Caution => ("Caution", danger, colors.diff_removed),
        }
    }

    fn list(
        &self,
        first: Option<u64>,
        items: &[Item],
        id: ElementId,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // Wide enough for the longest number, so every item's text starts at the same place.
        let after = items.len().saturating_sub(1) as u64;
        let last = first.map(|first| first.saturating_add(after));
        let digits = last.map_or(0, |last| last.to_string().len());
        let mark = MARK.0.max(digits as f32 * 9. + 4.);
        let inside = self.inside(width, dp(mark) + MARK_GAP, window);
        let items = items.iter().take_while(|_| self.goes_on(false));
        let items = items.enumerate().map(|(index, item)| {
            let id = child_id(&id, index.to_string());
            let line = self.text.line_height;
            let sign = match (item.done, first) {
                (Some(done), _) => self.tick(done).into_any_element(),
                (None, Some(first)) => {
                    format!("{}.", first.saturating_add(index as u64)).into_any_element()
                }
                (None, None) => "•".into_any_element(),
            };
            div()
                .flex()
                .w_full()
                .gap(MARK_GAP)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_end()
                        .w(dp(mark))
                        .h(line)
                        .text_color(self.colors.text_muted)
                        .child(sign),
                )
                .child(div().flex_1().min_w_0().child(self.column(
                    &item.blocks,
                    true,
                    &id,
                    inside,
                    window,
                    cx,
                )))
        });
        let items: Vec<_> = items.collect();
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(ITEM_GAP)
            .children(items)
            .into_any_element()
    }

    fn tick(&self, done: bool) -> impl IntoElement + use<> {
        let colors = &self.colors;
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(MARK)
            .rounded(dp(3.))
            .border_1()
            .border_color(match done {
                true => colors.text_muted,
                false => colors.text_faint,
            })
            .children(done.then(|| {
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(colors.text)
            }))
    }

    fn section_title(
        &self,
        index: usize,
        summary: &Text,
        open: bool,
        id: &ElementId,
    ) -> AnyElement {
        let icon = match open {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        };
        let text = match summary.is_empty() {
            true => Text {
                text: "Details".into(),
                ..Text::default()
            },
            false => summary.clone(),
        };
        let handler = self.look.on_section.clone();
        let label = SharedString::from(text.text.clone());
        div()
            .id(child_id(id, "title"))
            .debug_selector(move || format!("section:{label}"))
            .flex()
            .gap_1p5()
            .text_color(self.colors.text_strong)
            .on_click_callback(handler.map(|handler| -> Callback<()> {
                Rc::new(move |(), window, cx| handler(index, window, cx))
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(self.text.line_height)
                    .child(
                        Icon::new(icon)
                            .size(IconSize::Small)
                            .color(self.colors.text_muted),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.prose(child_id(id, "summary"), &text)),
            )
            .into_any_element()
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
