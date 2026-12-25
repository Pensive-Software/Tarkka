//! Builds a document's blocks from what the markdown parser reads, and from the HTML people write
//! in between.

mod table;

use std::{borrow::Cow, mem};

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream,
};

use crate::{
    Alert, Align, Block, Code, Document, Item, Link, Style, Table, Text, emoji,
    html::{self, Part},
    links,
    parse::table::{Cell, Rows},
};

/// How far blocks nest inside others. Deeper ones go in the last that fits, so nothing that walks
/// the blocks runs out of stack.
const DEEPEST: usize = 16;

/// Reads `markdown`. In a `comment`, a line break stays one, `#12` is a link and `:tada:` is an
/// emoji.
pub(crate) fn parse(markdown: &str, comment: bool) -> Document {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let mut builder = Builder {
        comment,
        ..Builder::default()
    };
    builder.layers.push(Layer::default());
    // An HTML block comes a line at a time, and a comment in it may run over several.
    let mut html = String::new();
    for event in TextMergeStream::new(Parser::new_ext(markdown, options)) {
        match event {
            Event::Html(line) => html.push_str(&line),
            Event::End(TagEnd::HtmlBlock) => builder.html(&mem::take(&mut html)),
            event => builder.event(event),
        }
    }
    builder.finish()
}

/// What's open around the text being read.
#[derive(Default)]
struct Layer {
    kind: Kind,
    /// Whether an HTML tag opened it, so another may close it.
    tagged: bool,
    /// Whether what's in it goes straight in the one around it.
    flat: bool,
    blocks: Vec<Block>,
}

#[derive(Default)]
enum Kind {
    #[default]
    Document,
    Quote,
    Alert(Alert),
    /// What a `<dl>` explains, set apart by its style as there's no block for it.
    Term,
    List {
        first: Option<u64>,
        items: Vec<Item>,
    },
    Item {
        done: Option<bool>,
    },
    Section {
        index: usize,
        summary: Text,
        open: bool,
    },
    /// An HTML table. What's in it but in no cell goes before it.
    Table(Rows),
    Cell {
        cell: Cell,
        /// How many blocks of code come before it.
        code: usize,
    },
}

#[derive(Default)]
struct Builder {
    comment: bool,
    layers: Vec<Layer>,
    code: Vec<Code>,
    sections: usize,
    /// The words since the last block.
    text: Text,
    /// How many of each style are open around them.
    strong: usize,
    emphasis: usize,
    struck: usize,
    mono: usize,
    /// The links open around them, with nothing for one that can't be followed.
    links: Vec<Option<Link>>,
    heading: Option<u8>,
    /// Whether the last block of code is still being read.
    in_code: bool,
    /// What the image being read says it shows, and its address.
    image: Option<(String, Option<String>)>,
    /// The markdown table being read, whose cells hold text and nothing else.
    table: Option<Table>,
    /// The cells of its row being read.
    cells: Vec<Text>,
    /// Whether a section's title is being read.
    summary: bool,
}

impl Builder {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.words(&text),
            Event::Code(code) => {
                self.mono += 1;
                self.words(&code);
                self.mono -= 1;
            }
            Event::InlineHtml(html) => self.html(&html),
            Event::SoftBreak => self.words(match self.comment || self.in_code {
                true => "\n",
                false => " ",
            }),
            Event::HardBreak => self.words("\n"),
            Event::Rule => self.add(Block::Rule),
            Event::TaskListMarker(ticked) => {
                if let Some(Kind::Item { done }) = self.layers.last_mut().map(|top| &mut top.kind) {
                    *done = Some(ticked);
                }
            }
            // Read whole before this, or never asked for.
            Event::Html(_)
            | Event::FootnoteReference(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            // Markdown reads on in a `<pre>` after an empty line.
            Tag::Paragraph | Tag::Heading { .. } if self.in_code => {
                self.break_text();
                self.words("\n");
            }
            Tag::Heading { level, .. } => {
                self.break_text();
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(kind) => self.open(match kind {
                None => Kind::Quote,
                Some(kind) => Kind::Alert(match kind {
                    BlockQuoteKind::Note => Alert::Note,
                    BlockQuoteKind::Tip => Alert::Tip,
                    BlockQuoteKind::Important => Alert::Important,
                    BlockQuoteKind::Warning => Alert::Warning,
                    BlockQuoteKind::Caution => Alert::Caution,
                }),
            }),
            Tag::List(first) => self.open(Kind::List {
                first,
                items: Vec::new(),
            }),
            Tag::Item => self.open(Kind::Item { done: None }),
            Tag::CodeBlock(kind) => {
                self.start_code(match &kind {
                    CodeBlockKind::Fenced(info) => language(info),
                    CodeBlockKind::Indented => None,
                });
            }
            Tag::Table(columns) => {
                self.finish_text();
                self.table = Some(Table {
                    columns: columns.into_iter().map(align).collect(),
                    ..Table::default()
                });
            }
            Tag::Strong => self.strong += 1,
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link { dest_url, .. } => self.links.push(Link::to(&dest_url)),
            Tag::Image { dest_url, .. } => {
                self.image = Some((String::new(), address(&dest_url)));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) if self.in_code => self.heading = None,
            TagEnd::Paragraph => self.finish_text(),
            TagEnd::Heading(_) => {
                self.finish_text();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => {
                self.finish_text();
                // What tags left open in it ends with it.
                for _ in 0..=self.tagged().count() {
                    self.close();
                }
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.push(Block::Table(table));
                }
            }
            TagEnd::TableHead => {
                let titles = mem::take(&mut self.cells);
                if let Some(table) = &mut self.table
                    && titles.iter().any(|title| !title.is_empty())
                {
                    table.titles = titles;
                }
            }
            TagEnd::TableRow => {
                let cells = mem::take(&mut self.cells);
                if let Some(table) = &mut self.table {
                    table.rows.push(cells);
                }
            }
            TagEnd::TableCell => {
                let cell = self.take_text();
                self.cells.push(cell);
            }
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => self.end_image(),
            _ => {}
        }
    }

    /// Adds what markdown would for the same tags. Other blocks become paragraphs, and other tags
    /// around words are dropped.
    fn html(&mut self, html: &str) {
        for part in html::parts(html) {
            let tag = match part {
                Part::Text(text) => {
                    self.spaced(&text);
                    continue;
                }
                Part::Tag(tag) => tag,
            };
            let count = |open: &mut usize| match tag.closes {
                true => *open = open.saturating_sub(1),
                false => *open += 1,
            };
            match (tag.name.as_str(), tag.closes) {
                ("b" | "strong", _) => count(&mut self.strong),
                ("i" | "em", _) => count(&mut self.emphasis),
                ("s" | "del" | "strike", _) => count(&mut self.struck),
                ("code" | "kbd" | "samp" | "tt", closes) => {
                    count(&mut self.mono);
                    if self.in_code && !closes {
                        self.name_code(tag.attribute("class").as_deref().and_then(class_language));
                    }
                }
                ("a", false) => {
                    let to = tag.attribute("href");
                    self.links.push(to.and_then(|to| Link::to(&to)));
                }
                ("a", true) => {
                    self.links.pop();
                }
                ("br", _) => self.words("\n"),
                ("img", false) => {
                    let source = tag.attribute("src").and_then(|source| address(&source));
                    self.image = Some((tag.attribute("alt").unwrap_or_default(), source));
                    self.end_image();
                }
                ("hr" | "details" | "summary", _) if self.table.is_some() => self.break_text(),
                ("hr", _) => self.add(Block::Rule),
                ("details", false) => {
                    self.open_tag(Kind::Section {
                        index: self.sections,
                        summary: Text::default(),
                        open: tag.attribute("open").is_some(),
                    });
                    self.sections += 1;
                }
                ("details", true) => {
                    self.close_tag(|kind| matches!(kind, Kind::Section { .. }));
                }
                ("summary", false) => {
                    self.finish_text();
                    self.summary = self.wants_title();
                }
                ("summary", true) => self.finish_text(),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", closes) => {
                    self.break_text();
                    self.heading = (!closes).then(|| tag.name.as_bytes()[1] - b'0');
                }
                ("blockquote" | "dl" | "dt" | "dd" | "ul" | "ol" | "li" | "pre" | "table", _)
                    if self.holds_text() =>
                {
                    self.break_text()
                }
                ("blockquote", false) => self.open_tag(Kind::Quote),
                ("blockquote", true) => self.close_tag(|kind| matches!(kind, Kind::Quote)),
                ("dl", false) => self.finish_text(),
                ("dl" | "dt" | "dd", closes) => {
                    // The end of a term may be left out.
                    self.close_tag(|kind| matches!(kind, Kind::Term));
                    if tag.name == "dt" && !closes {
                        self.open_tag(Kind::Term);
                        self.strong += 1;
                    }
                }
                ("ul" | "ol", false) => {
                    let first = tag.attribute("start").and_then(|first| first.parse().ok());
                    self.open_tag(Kind::List {
                        first: (tag.name == "ol").then(|| first.unwrap_or(1)),
                        items: Vec::new(),
                    });
                }
                ("ul" | "ol", true) => self.close_tag(|kind| matches!(kind, Kind::List { .. })),
                ("li", closes) => {
                    self.end_item();
                    if !closes {
                        self.open_tag(Kind::Item { done: None });
                    }
                }
                ("pre", false) => {
                    self.start_code(None);
                    self.name_code(tag.attribute("lang").as_deref().and_then(language));
                }
                ("pre", true) => self.finish_text(),
                ("table", false) => self.open_tag(Kind::Table(Rows::default())),
                ("table", true) => self.close_tag(|kind| matches!(kind, Kind::Table(_))),
                ("caption" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td", closes) => {
                    match (self.end_cell(), tag.name.as_str()) {
                        (None, _) | (_, "caption") => {}
                        (Some(_), "th" | "td") if closes => {}
                        (Some(_), "th" | "td") => self.open_tag(Kind::Cell {
                            cell: Cell::new(&tag),
                            code: self.code.len(),
                        }),
                        (Some(rows), _) => rows.read(&tag),
                    }
                }
                ("p" | "div" | "center", _) => self.break_text(),
                _ => {}
            }
        }
    }

    /// Whether a `<summary>` here is a section's title, which only the first one is.
    fn wants_title(&self) -> bool {
        let top = self.layers.last().map(|layer| &layer.kind);
        matches!(top, Some(Kind::Section { summary, .. }) if summary.is_empty())
    }

    /// Whether what's being read is one text, whatever blocks its tags would make.
    fn holds_text(&self) -> bool {
        self.table.is_some() || self.summary
    }

    /// Adds text as it's written.
    fn words(&mut self, text: &str) {
        if self.in_code {
            return (self.code.last_mut().expect("the code being read"))
                .text
                .push_str(text);
        }
        if let Some((alt, _)) = &mut self.image {
            return alt.push_str(text);
        }
        let style = Style {
            strong: self.strong > 0,
            emphasis: self.emphasis > 0,
            struck: self.struck > 0,
            code: self.mono > 0,
        };
        let link = self.links.iter().rev().flatten().next();
        // An address that's shown is shown as it is.
        let bare = matches!(link, Some(Link::Address(address)) if address == text);
        if style.code || bare {
            return self.text.push(text, style, link);
        }
        let shown = |text| match self.comment {
            true => Cow::from(emoji::shown(text)),
            false => Cow::from(text),
        };
        if link.is_some() {
            return self.text.push(&shown(text), style, link);
        }
        let mut at = 0;
        for (range, link) in links::find(text, self.comment) {
            self.text.push(&shown(&text[at..range.start]), style, None);
            self.text.push(&text[range.clone()], style, Some(&link));
            at = range.end;
        }
        self.text.push(&shown(&text[at..]), style, None);
    }

    /// Adds text from HTML, where any amount of space is one outside a `<pre>`.
    fn spaced(&mut self, text: &str) {
        if self.in_code {
            let starts = self.code.last().is_some_and(|code| code.text.is_empty());
            let first = text.strip_prefix('\n').filter(|_| starts);
            return self.words(first.unwrap_or(text));
        }
        let before = &self.text.text;
        let mut after_space =
            before.is_empty() || before.ends_with(|c: char| c.is_ascii_whitespace());
        let kept = text.chars().filter_map(|c| {
            // The spaces HTML has names for, such as `&nbsp;`, stay as they are.
            let space = c.is_ascii_whitespace();
            let kept = !(space && after_space);
            after_space = space;
            kept.then_some(if space { ' ' } else { c })
        });
        let spaced: String = kept.collect();
        self.words(&spaced);
    }

    /// Ends the block before or after a tag, which in a cell or a section's title only starts a
    /// line, since those hold one text whatever it's made of. So does code.
    fn break_text(&mut self) {
        if self.in_code {
            let code = &self.code.last().expect("the code being read").text;
            if !code.is_empty() && !code.ends_with('\n') {
                self.words("\n");
            }
            return;
        }
        if !self.holds_text() {
            return self.finish_text();
        }
        if !self.text.text.is_empty() && !self.text.text.ends_with('\n') {
            self.text.push("\n", Style::default(), None);
        }
    }

    /// Ends the block that the words since the last one make, if there are any.
    fn finish_text(&mut self) {
        if self.in_code {
            return self.end_code();
        }
        if self.table.is_some() {
            return self.break_text();
        }
        if self.summary {
            return self.end_summary();
        }
        let text = self.take_text();
        if !text.is_empty() {
            self.push(match self.heading {
                Some(level) => Block::Heading(level, text),
                None => Block::Paragraph(text),
            });
        }
    }

    fn take_text(&mut self) -> Text {
        mem::take(&mut self.text).trimmed()
    }

    fn push(&mut self, block: Block) {
        self.extend([block]);
    }

    fn extend(&mut self, blocks: impl IntoIterator<Item = Block>) {
        let top = self.layers.last_mut().expect("the document stays open");
        match &mut top.kind {
            // HTML may put blocks between items, which go in the one before.
            Kind::List { items, .. } if !items.is_empty() => {
                let item = items.last_mut().expect("an item");
                item.blocks.extend(blocks);
            }
            _ => top.blocks.extend(blocks),
        }
    }

    /// Adds `block` after the words before it.
    fn add(&mut self, block: Block) {
        self.finish_text();
        self.push(block);
    }

    fn open(&mut self, kind: Kind) {
        self.finish_text();
        self.layers.push(Layer {
            kind,
            tagged: false,
            flat: self.layers.len() >= DEEPEST,
            blocks: Vec::new(),
        });
    }

    fn open_tag(&mut self, kind: Kind) {
        self.open(kind);
        let top = self.layers.last_mut().expect("the layer just opened");
        top.tagged = true;
    }

    /// The innermost layers that tags opened, up to one that markdown did.
    fn tagged(&self) -> impl Iterator<Item = &Kind> {
        let layers = self.layers.iter().rev();
        layers
            .take_while(|layer| layer.tagged)
            .map(|layer| &layer.kind)
    }

    /// Closes the innermost layer that a tag opened and `ends` picks, with all that's open in it.
    fn close_tag(&mut self, ends: fn(&Kind) -> bool) {
        self.finish_text();
        let inside = self.tagged().position(ends);
        if let Some(inside) = inside {
            for _ in 0..=inside {
                self.close();
            }
        }
    }

    /// Closes the item being read of the innermost list, whose end tag may be left out.
    fn end_item(&mut self) {
        self.finish_text();
        let in_item = self.tagged().find_map(|kind| match kind {
            Kind::List { .. } => Some(false),
            Kind::Item { .. } => Some(true),
            _ => None,
        });
        if in_item == Some(true) {
            self.close_tag(|kind| matches!(kind, Kind::Item { .. }));
        }
    }

    /// Closes the cell being read of the innermost table, whose end tag may be left out, and gives
    /// that table's rows. Outside a table it only ends the text.
    fn end_cell(&mut self) -> Option<&mut Rows> {
        let inside = self
            .tagged()
            .position(|kind| matches!(kind, Kind::Table(_)));
        let Some(inside) = inside.filter(|_| !self.holds_text()) else {
            self.break_text();
            return None;
        };
        self.finish_text();
        for _ in 0..inside {
            self.close();
        }
        match &mut self.layers.last_mut()?.kind {
            Kind::Table(rows) => Some(rows),
            _ => None,
        }
    }

    /// Closes the innermost layer.
    fn close(&mut self) {
        let layer = self.layers.pop().expect("a layer to close");
        let around = self.layers.last_mut().expect("the document stays open");
        let blocks = layer.blocks;
        let block = match layer.kind {
            Kind::Item { done } => {
                if let Kind::List { items, .. } = &mut around.kind
                    && !around.flat
                {
                    items.push(Item { done, blocks });
                } else {
                    self.extend(blocks);
                }
                return;
            }
            Kind::Cell { mut cell, code } => {
                cell.text = table::cell_text(blocks, &self.code);
                self.code.truncate(code);
                if let Kind::Table(rows) = &mut around.kind {
                    rows.push(cell);
                }
                return;
            }
            Kind::Table(rows) => {
                self.extend(blocks);
                return self.extend(rows.into_blocks());
            }
            Kind::Term => {
                self.strong = self.strong.saturating_sub(1);
                return self.extend(blocks);
            }
            Kind::Section { summary, .. } if layer.flat => {
                let title = (!summary.is_empty()).then_some(Block::Paragraph(summary));
                return self.extend(title.into_iter().chain(blocks));
            }
            _ if layer.flat => return self.extend(blocks),
            Kind::Document => return,
            Kind::Quote => Block::Quote(blocks),
            Kind::Alert(alert) => Block::Alert(alert, blocks),
            Kind::List { first, items } => {
                // What HTML has before the first item.
                self.extend(blocks);
                if items.is_empty() {
                    return;
                }
                Block::List { first, items }
            }
            Kind::Section {
                index,
                summary,
                open,
            } => Block::Section {
                index,
                summary,
                open,
                blocks,
            },
        };
        self.push(block);
    }

    fn start_code(&mut self, language: Option<String>) {
        self.finish_text();
        self.in_code = true;
        self.code.push(Code {
            language,
            text: String::new(),
        });
    }

    /// Gives the code in a `<pre>` the language a tag names. Only a fence can suggest a change.
    fn name_code(&mut self, language: Option<String>) {
        let code = self.code.last_mut().expect("the code being read");
        if let Some(language) = language.filter(|language| language != "suggestion") {
            code.language = Some(language);
        }
    }

    fn end_code(&mut self) {
        self.in_code = false;
        let code = self.code.last_mut().expect("the code being read");
        // A suggestion of one empty line isn't one of no lines.
        if !code.is_suggestion() {
            let text = code.text.trim_end_matches(['\n', '\r']);
            code.text.truncate(text.len());
        }
        self.push(Block::Code(self.code.len() - 1));
    }

    fn end_image(&mut self) {
        let Some((alt, source)) = self.image.take() else {
            return;
        };
        if self.holds_text() || self.in_code {
            return self.words(&alt);
        }
        // What it links to, when that's something else.
        let link = self.links.iter().rev().flatten().next();
        let address = match link {
            Some(Link::Address(address)) => Some(address.clone()),
            _ => source,
        };
        self.add(Block::Image { alt, address });
    }

    fn end_summary(&mut self) {
        if mem::take(&mut self.summary) {
            let title = self.take_text();
            let top = self.layers.last_mut().expect("the document stays open");
            if let Kind::Section { summary, .. } = &mut top.kind {
                *summary = title;
            }
        }
    }

    fn finish(mut self) -> Document {
        self.finish_text();
        while self.layers.len() > 1 {
            self.close();
        }
        let blocks = self.layers.pop().expect("the document stays open").blocks;
        Document {
            blocks,
            code: self.code,
        }
    }
}

/// The language that what's written after a fence names.
fn language(info: &str) -> Option<String> {
    // More may follow the name, as in `rust,ignore`.
    let name = info.split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | ':'));
    let name = name.into_iter().next()?;
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

/// The language that a tag's `class` names, as in `language-rust`.
fn class_language(class: &str) -> Option<String> {
    let mut classes = class.split_whitespace();
    language(classes.find_map(|class| class.strip_prefix("language-"))?)
}

fn align(alignment: Alignment) -> Align {
    match alignment {
        Alignment::None | Alignment::Left => Align::Start,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::End,
    }
}

fn address(url: &str) -> Option<String> {
    match Link::to(url)? {
        Link::Address(address) => Some(address),
        Link::Reference(_) => None,
    }
}

#[cfg(test)]
mod tests;
