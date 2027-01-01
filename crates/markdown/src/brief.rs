//! The start of a document on one line, for where that's all there's room for.

use crate::{Block, Document, Style, Text};

/// Enough to run past the end of any line it's shown on.
const LONGEST: usize = 400;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brief {
    /// What it starts with, when that isn't words.
    pub holds: Option<Holds>,
    pub text: Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
    Suggestion,
    Code,
    Table,
    /// An image and what it says it shows, which may be nothing.
    Image(String),
}

impl Document {
    pub fn brief(&self) -> Brief {
        let mut brief = Brief::default();
        self.add(&self.blocks, &mut brief);
        let line = &mut brief.text;
        // Each is as long as what takes its place, so the spans stay where they are.
        line.text = line.text.replace(['\n', '\t'], " ");
        let mut end = line.text.len().min(LONGEST);
        while !line.text.is_char_boundary(end) {
            end -= 1;
        }
        brief.text = std::mem::take(line).cut(0..end);
        brief
    }

    fn add(&self, blocks: &[Block], brief: &mut Brief) {
        for block in blocks {
            if brief.text.text.len() > LONGEST {
                return;
            }
            let mut words = |text: &Text| {
                if !brief.text.is_empty() && !text.is_empty() {
                    brief.text.push(" ", Style::default(), None);
                }
                brief.text.append(text);
            };
            let holds = match block {
                Block::Heading(_, text) | Block::Paragraph(text) => {
                    words(text);
                    continue;
                }
                Block::Section {
                    summary, blocks, ..
                } => {
                    words(summary);
                    self.add(blocks, brief);
                    continue;
                }
                Block::List { items, .. } => {
                    for item in items {
                        self.add(&item.blocks, brief);
                    }
                    continue;
                }
                Block::Quote(blocks) | Block::Alert(_, blocks) => {
                    self.add(blocks, brief);
                    continue;
                }
                Block::Rule => continue,
                Block::Table(_) => Holds::Table,
                Block::Code(index) if self.code[*index].is_suggestion() => Holds::Suggestion,
                Block::Code(_) => Holds::Code,
                Block::Image(image) => Holds::Image(image.alt.clone()),
            };
            if brief.text.is_empty() {
                brief.holds.get_or_insert(holds);
            }
        }
    }
}
