//! Builds a document's blocks from what the markdown parser reads, and from the HTML people write
//! in between.

use std::mem;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};

use crate::{
    Alert, Align, Block, Code, Document, Item, Link, Style, Table, Text,
    html::{self, Part},
    links,
};

/// How far blocks nest inside others. Deeper ones go in the last that fits, so nothing that walks
/// the blocks runs out of stack.
const DEEPEST: usize = 16;

/// Reads `markdown`. In a `comment`, a line break stays one and `#12` is a link.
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
    let mut html = None;
    for event in Parser::new_ext(markdown, options) {
        match event {
            // An HTML block comes a line at a time, and a comment in it may run over several.
            Event::Start(Tag::HtmlBlock) => html = Some(String::new()),
            Event::End(TagEnd::HtmlBlock) => builder.html(&html.take().unwrap_or_default()),
            Event::Html(line) => match &mut html {
                Some(html) => html.push_str(&line),
                None => builder.html(&line),
            },
            event => builder.event(event),
        }
    }
    builder.finish()
}

/// What's open around the text being read.
#[derive(Default)]
struct Layer {
    kind: Kind,
    /// Whether HTML opened it, which is then all that closes it.
    html: bool,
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
}

impl Kind {
    fn is(&self, other: &Kind) -> bool {
        mem::discriminant(self) == mem::discriminant(other)
    }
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
    /// The block of code being read, and its language.
    block: Option<(Option<String>, String)>,
    image: Option<(String, Option<String>)>,
    /// The table being read. Its cells hold text and nothing else.
    table: Option<Table>,
    /// Whether its first row is its titles.
    titled: bool,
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
            Event::SoftBreak => self.words(if self.comment { "\n" } else { " " }),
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
            Tag::Heading { level, .. } => {
                self.finish_text();
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(kind) => self.open(
                match kind {
                    None => Kind::Quote,
                    Some(kind) => Kind::Alert(match kind {
                        BlockQuoteKind::Note => Alert::Note,
                        BlockQuoteKind::Tip => Alert::Tip,
                        BlockQuoteKind::Important => Alert::Important,
                        BlockQuoteKind::Warning => Alert::Warning,
                        BlockQuoteKind::Caution => Alert::Caution,
                    }),
                },
                false,
            ),
            Tag::List(first) => self.open(
                Kind::List {
                    first,
                    items: Vec::new(),
                },
                false,
            ),
            Tag::Item => self.open(Kind::Item { done: None }, false),
            Tag::CodeBlock(kind) => {
                self.finish_text();
                self.block = Some((language(kind), String::new()));
            }
            Tag::Table(columns) => {
                self.finish_text();
                self.table = Some(Table {
                    columns: columns.into_iter().map(align).collect(),
                    ..Table::default()
                });
            }
            Tag::TableHead => {
                self.start_row();
                self.titled = true;
            }
            Tag::TableRow => self.start_row(),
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
            TagEnd::Paragraph => self.finish_text(),
            TagEnd::Heading(_) => {
                self.finish_text();
                self.heading = None;
            }
            TagEnd::BlockQuote(None) => self.close(&Kind::Quote, false),
            TagEnd::BlockQuote(Some(_)) => self.close(&Kind::Alert(Alert::Note), false),
            TagEnd::List(_) => self.close(&LIST, false),
            TagEnd::Item => self.close(&ITEM, false),
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::Table => self.end_table(),
            TagEnd::TableCell => self.end_cell(),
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

    /// Adds what markdown would for the same tags, and drops the rest.
    fn html(&mut self, html: &str) {
        for part in html::parts(html) {
            let tag = match part {
                Part::Text(text) if self.block.is_some() => {
                    self.words(&text);
                    continue;
                }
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
                // One in a block of code says what the block already does.
                ("code" | "kbd" | "samp" | "tt", _) if self.block.is_none() => {
                    count(&mut self.mono);
                }
                ("a", false) => {
                    let to = tag.attribute("href");
                    self.links.push(to.and_then(|to| Link::to(&to)));
                }
                ("a", true) => {
                    self.links.pop();
                }
                ("br", _) => self.words("\n"),
                ("hr", false) => self.add(Block::Rule),
                ("img", false) => {
                    let source = tag.attribute("src").and_then(|source| address(&source));
                    self.image = Some((tag.attribute("alt").unwrap_or_default(), source));
                    self.end_image();
                }
                ("p" | "div", _) => self.finish_text(),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", closes) => {
                    self.finish_text();
                    self.heading = (!closes).then(|| tag.name.as_bytes()[1] - b'0');
                }
                ("pre", false) => {
                    self.finish_text();
                    self.block = Some((None, String::new()));
                }
                ("pre", true) => self.end_code(),
                ("blockquote", false) => self.open(Kind::Quote, true),
                ("blockquote", true) => self.close(&Kind::Quote, true),
                ("ul", false) => self.open(LIST, true),
                ("ol", false) => {
                    let first = tag.attribute("start").and_then(|first| first.parse().ok());
                    self.open(
                        Kind::List {
                            first: Some(first.unwrap_or(1)),
                            items: Vec::new(),
                        },
                        true,
                    );
                }
                ("ul" | "ol", true) => self.close(&LIST, true),
                ("li", false) => {
                    // The one before it may have been left open.
                    if self.top().is(&ITEM) {
                        self.close(&ITEM, true);
                    }
                    self.open(ITEM, true);
                }
                ("li", true) => self.close(&ITEM, true),
                ("details", false) => {
                    let section = Kind::Section {
                        index: self.sections,
                        summary: Text::default(),
                        open: tag.attribute("open").is_some(),
                    };
                    if self.table.is_none() {
                        self.sections += 1;
                    }
                    self.open(section, true);
                }
                ("details", true) => self.close(&SECTION, true),
                ("summary", false) => {
                    self.finish_text();
                    self.summary = self.top().is(&SECTION);
                }
                ("summary", true) => self.end_summary(),
                ("table", false) if self.table.is_none() => {
                    self.finish_text();
                    self.table = Some(Table::default());
                }
                ("table", true) => self.end_table(),
                ("tr", false) => self.start_row(),
                ("th", true) => {
                    self.end_cell();
                    self.titled |= self
                        .table
                        .as_ref()
                        .is_some_and(|table| table.rows.len() == 1);
                }
                ("td", true) => self.end_cell(),
                _ => {}
            }
        }
    }

    fn top(&self) -> &Kind {
        &self.layers.last().expect("the document stays open").kind
    }

    /// Adds text as it's written.
    fn words(&mut self, text: &str) {
        if let Some((_, code)) = &mut self.block {
            code.push_str(text);
        } else if let Some((alt, _)) = &mut self.image {
            alt.push_str(text);
        } else {
            let style = Style {
                strong: self.strong > 0,
                emphasis: self.emphasis > 0,
                struck: self.struck > 0,
                code: self.mono > 0,
            };
            let link = self.links.iter().rev().flatten().next();
            self.text.push(text, style, link);
        }
    }

    /// Adds text from HTML, where any amount of space is one.
    fn spaced(&mut self, text: &str) {
        let ends = |text: &str| text.is_empty() || text.ends_with(char::is_whitespace);
        let mut spaced = String::with_capacity(text.len());
        for word in text.split_inclusive(char::is_whitespace) {
            let trimmed = word.trim_end();
            spaced.push_str(trimmed);
            let after = if spaced.is_empty() {
                &self.text.text
            } else {
                &spaced
            };
            if trimmed.len() < word.len() && !ends(after) {
                spaced.push(' ');
            }
        }
        self.words(&spaced);
    }

    /// Ends the block that the words since the last one make, if there are any.
    fn finish_text(&mut self) {
        if self.table.is_some() {
            // Whatever a cell's text is made of, it stays one text.
            if !self.text.text.is_empty() && !self.text.text.ends_with('\n') {
                self.text.push("\n", Style::default(), None);
            }
            return;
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
        let mut text = mem::take(&mut self.text).trimmed();
        links::link(&mut text, self.comment);
        text
    }

    fn push(&mut self, block: Block) {
        let top = self.layers.last_mut().expect("the document stays open");
        top.blocks.push(block);
    }

    /// Adds `block` after the words before it.
    fn add(&mut self, block: Block) {
        self.finish_text();
        if self.table.is_none() {
            self.push(block);
        }
    }

    fn open(&mut self, kind: Kind, html: bool) {
        self.finish_text();
        if self.table.is_none() {
            let flat = self.layers.len() >= DEEPEST;
            self.layers.push(Layer {
                kind,
                html,
                flat,
                blocks: Vec::new(),
            });
        }
    }

    /// Closes the nearest layer of `kind`, and those left open inside it. HTML closes only what
    /// HTML opened since the last thing markdown did.
    fn close(&mut self, kind: &Kind, html: bool) {
        self.finish_text();
        if self.table.is_some() {
            return;
        }
        let mut open = self.layers.iter().enumerate().skip(1).rev();
        let found = open
            .by_ref()
            .take_while(|(_, layer)| !html || layer.html)
            .find(|(_, layer)| layer.html == html && layer.kind.is(kind));
        if let Some((at, _)) = found {
            while self.layers.len() > at {
                self.close_top();
            }
        }
    }

    fn close_top(&mut self) {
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
                    around.blocks.extend(blocks);
                }
                return;
            }
            _ if layer.flat => {
                around.blocks.extend(blocks);
                return;
            }
            Kind::Document => return,
            Kind::Quote => Block::Quote(blocks),
            Kind::Alert(alert) => Block::Alert(alert, blocks),
            Kind::List { first, items } => {
                // Anything HTML put in a list outside its items.
                around.blocks.extend(blocks);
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
        around.blocks.push(block);
    }

    fn end_code(&mut self) {
        let Some((language, mut text)) = self.block.take() else {
            return;
        };
        // A suggestion of one empty line isn't one of no lines.
        if language.as_deref() != Some("suggestion") {
            text.truncate(text.trim_end_matches(['\n', '\r']).len());
        }
        if self.table.is_some() {
            self.mono += 1;
            self.words(&text);
            self.mono -= 1;
            return;
        }
        self.code.push(Code { language, text });
        self.push(Block::Code(self.code.len() - 1));
    }

    fn end_image(&mut self) {
        let Some((alt, source)) = self.image.take() else {
            return;
        };
        if self.table.is_some() || self.summary {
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

    fn start_row(&mut self) {
        if let Some(table) = &mut self.table {
            self.text = Text::default();
            table.rows.push(Vec::new());
        }
    }

    fn end_cell(&mut self) {
        if self.table.is_none() {
            return;
        }
        let text = self.take_text();
        let table = self.table.as_mut().expect("checked above");
        // HTML may leave the row out.
        if table.rows.is_empty() {
            table.rows.push(Vec::new());
        }
        table.rows.last_mut().expect("just added").push(text);
    }

    fn end_table(&mut self) {
        let Some(mut table) = self.table.take() else {
            return;
        };
        self.text = Text::default();
        if mem::take(&mut self.titled) {
            table.titles = table.rows.remove(0);
        }
        table.rows.retain(|row| !row.is_empty());
        let rows = table.rows.iter().chain([&table.titles]);
        let columns = rows.map(Vec::len).max().unwrap_or_default();
        let columns = columns.max(table.columns.len());
        if columns == 0 {
            return;
        }
        table.columns.resize(columns, Align::Start);
        for row in &mut table.rows {
            row.resize(columns, Text::default());
        }
        if table.titles.iter().all(Text::is_empty) {
            table.titles.clear();
        } else {
            table.titles.resize(columns, Text::default());
        }
        self.push(Block::Table(table));
    }

    fn finish(mut self) -> Document {
        self.end_code();
        self.end_table();
        self.finish_text();
        while self.layers.len() > 1 {
            self.close_top();
        }
        let blocks = self.layers.pop().expect("the document stays open").blocks;
        Document {
            blocks,
            code: self.code,
        }
    }
}

/// Any of its kind, for finding one.
const LIST: Kind = Kind::List {
    first: None,
    items: Vec::new(),
};
const ITEM: Kind = Kind::Item { done: None };
const SECTION: Kind = Kind::Section {
    index: 0,
    summary: Text {
        text: String::new(),
        spans: Vec::new(),
    },
    open: false,
};

fn language(kind: CodeBlockKind) -> Option<String> {
    let CodeBlockKind::Fenced(info) = kind else {
        return None;
    };
    // More may follow the name, as in `rust,ignore`.
    let name = info.split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | ':'));
    let name = name.into_iter().next()?;
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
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
