//! Markdown as blocks of styled text, for a view to draw. Independent of GPUI.

mod brief;
mod emoji;
mod html;
mod links;
mod parse;
mod text;

use parse::Reads;

pub use brief::{Brief, Holds};
pub use text::{Link, Span, Style, Text};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// The blocks of code in it, which [`Block::Code`] names by their place here.
    pub code: Vec<Code>,
}

impl Document {
    /// Reads a comment or a description as GitHub does: a line break stays one, `#12` is a link and
    /// `:tada:` is an emoji.
    pub fn comment(markdown: &str) -> Self {
        parse::parse(markdown, Reads::Comment, None)
    }

    /// The same for one in a repository, where `#12` leads to the address `issues` with `12` after
    /// it.
    pub fn comment_in(markdown: &str, issues: &str) -> Self {
        parse::parse(markdown, Reads::Comment, Some(issues.into()))
    }

    /// Reads documentation, whose lines run on into one another. A language server puts it together
    /// from parts that may be empty, so rules with nothing to divide are left out.
    pub fn docs(markdown: &str) -> Self {
        let mut document = parse::parse(markdown, Reads::Docs, None);
        let Self { blocks, code } = &mut document;
        blocks.retain(|block| !matches!(block, Block::Code(at) if code[*at].text.is_empty()));
        blocks.dedup_by(|next, last| (&*next, &*last) == (&Block::Rule, &Block::Rule));
        if blocks.last() == Some(&Block::Rule) {
            blocks.pop();
        }
        if blocks.first() == Some(&Block::Rule) {
            blocks.remove(0);
        }
        document
    }

    /// Reads a file in a repository as GitHub does: lines run on into one another, and a link or an
    /// image can name another file by its path.
    pub fn file(markdown: &str) -> Self {
        parse::parse(markdown, Reads::File, None)
    }

    /// Every image that's drawn as one, in order, those in closed sections too.
    pub fn images(&self) -> Vec<&Image> {
        let mut images = Vec::new();
        find_images(&self.blocks, &mut images);
        images
    }
}

fn find_images<'a>(blocks: &'a [Block], found: &mut Vec<&'a Image>) {
    for block in blocks {
        match block {
            Block::Images(images, _) => found.extend(images),
            Block::Quote(blocks) | Block::Alert(_, blocks) | Block::Section { blocks, .. } => {
                find_images(blocks, found);
            }
            Block::List { items, .. } => {
                items
                    .iter()
                    .for_each(|item| find_images(&item.blocks, found));
            }
            Block::Table(table) => {
                let cells = table.rows.iter().flatten();
                for cell in table.titles.iter().chain(cells) {
                    find_images(cell, found);
                }
            }
            Block::Heading(..) | Block::Paragraph(_) | Block::Code(_) | Block::Rule => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// The level counts from 1.
    Heading(u8, Text),
    Paragraph(Text),
    List {
        /// The first number, for a numbered list.
        first: Option<u64>,
        items: Vec<Item>,
    },
    Quote(Vec<Block>),
    Alert(Alert, Vec<Block>),
    Table(Table),
    /// The place of its code in [`Document::code`].
    Code(usize),
    /// A part that opens and closes.
    Section {
        index: usize,
        summary: Text,
        open: bool,
        blocks: Vec<Block>,
    },
    /// The images that start a line, at least one, and the words after them on it, if any.
    Images(Vec<Image>, Text),
    Rule,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// What it says it shows, which may be nothing.
    pub alt: String,
    /// Where its file is, unless that's an address only a web page could follow. In a file, it can be
    /// the path of another one.
    pub source: Option<String>,
    /// Where a click on it goes. That's its own file when it isn't in a link, or nowhere in a file.
    pub address: Option<String>,
    /// The size it's given in HTML, in pixels.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Whether it's done, in a list of tasks.
    pub done: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

/// Every row has as many cells as there are columns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<Align>,
    /// Empty when no column has a title.
    pub titles: Vec<TableCell>,
    pub rows: Vec<Vec<TableCell>>,
}

/// Only paragraphs and images.
pub type TableCell = Vec<Block>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub language: Option<String>,
    /// Without the last line's end, unless it's a suggestion.
    pub text: String,
}

impl Code {
    pub fn is_suggestion(&self) -> bool {
        self.language.as_deref() == Some("suggestion")
    }
}
