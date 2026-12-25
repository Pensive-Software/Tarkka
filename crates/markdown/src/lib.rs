//! Markdown as blocks of styled text, for a view to draw. Independent of GPUI.

mod brief;
mod emoji;
mod html;
mod links;
mod parse;
mod text;

pub use brief::{Brief, Holds};
pub use text::{Link, Span, Style, Text};

/// Markdown that has been read.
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
        parse::parse(markdown, true)
    }

    /// Reads documentation, whose lines run on into one another. A language server puts it together
    /// from parts that may be empty, so rules with nothing to divide are left out.
    pub fn docs(markdown: &str) -> Self {
        let mut document = parse::parse(markdown, false);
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A heading and its level, from 1.
    Heading(u8, Text),
    Paragraph(Text),
    List {
        /// The first item's number, in a numbered list.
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
        /// Which of the document's sections it is, in order.
        index: usize,
        summary: Text,
        /// Whether it starts open.
        open: bool,
        blocks: Vec<Block>,
    },
    Image {
        /// What it says it shows, which may be nothing.
        alt: String,
        address: Option<String>,
    },
    Rule,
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
    pub titles: Vec<Text>,
    pub rows: Vec<Vec<Text>>,
}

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
    /// Whether it's a change someone suggests to the lines they're commenting on.
    pub fn is_suggestion(&self) -> bool {
        self.language.as_deref() == Some("suggestion")
    }
}
