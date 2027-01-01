//! Lays out the cells of an HTML table as markdown's: a row of titles over others, all as wide,
//! with nothing but text and images in them.

use std::{collections::BTreeSet, mem, ops::Range};

use crate::{Align, Block, Code, Image, Item, Link, Style, Table, TableCell, Text, html::Tag};

/// The most cells to lay out. Every row is filled up to the widest, so a short comment could
/// otherwise make millions.
const MOST_CELLS: usize = 1 << 16;
/// The most columns one cell may cover, as in a browser.
const MOST_COVERED: usize = 1000;

#[derive(Default)]
pub(super) struct Rows {
    rows: Vec<Row>,
    /// Whether the ones being read are in its `<thead>`.
    in_head: bool,
    /// Whether the next cell goes in the last one.
    open: bool,
}

struct Row {
    in_head: bool,
    cells: Vec<Cell>,
}

pub(super) struct Cell {
    title: bool,
    align: Option<Align>,
    columns: usize,
    rows: usize,
    /// The first of those columns, known once every cell is read.
    column: usize,
    pub blocks: TableCell,
}

impl Cell {
    pub fn new(tag: &Tag) -> Self {
        let covered = |name| tag.attribute(name).and_then(|count| count.parse().ok());
        let align = tag.attribute("align").unwrap_or_default();
        Self {
            title: tag.name == "th",
            align: match align.to_ascii_lowercase().as_str() {
                "center" => Some(Align::Center),
                "right" => Some(Align::End),
                _ => None,
            },
            columns: covered("colspan").unwrap_or(1).clamp(1, MOST_COVERED),
            rows: match covered("rowspan") {
                // All the rows that are left.
                Some(0) => usize::MAX,
                rows => rows.unwrap_or(1),
            },
            column: 0,
            blocks: Vec::new(),
        }
    }
}

impl Rows {
    /// Reads the start or end of a row, or of a part of the table that holds some.
    pub fn read(&mut self, tag: &Tag) {
        self.open = false;
        if tag.name != "tr" {
            self.in_head = tag.name == "thead" && !tag.closes;
        } else if !tag.closes {
            self.start_row();
        }
    }

    fn start_row(&mut self) {
        self.open = true;
        self.rows.push(Row {
            in_head: self.in_head,
            cells: Vec::new(),
        });
    }

    pub fn push(&mut self, cell: Cell) {
        // The start of a row may be left out.
        if !self.open {
            self.start_row();
        }
        let row = self.rows.last_mut().expect("the row just started");
        row.cells.push(cell);
    }

    /// The table they make, or a paragraph for each cell when that's too large. A cell that covers
    /// several is in the first of them, and leaves the others empty.
    pub fn into_blocks(mut self) -> Vec<Block> {
        self.place();
        let mut rows = self.rows;
        rows.retain(|row| !row.cells.is_empty());
        let cells = || rows.iter().flat_map(|row| &row.cells);
        // Only the columns a cell starts in, since the others would be empty.
        let columns: BTreeSet<_> = cells().map(|cell| cell.column).collect();
        let columns: Vec<_> = columns.into_iter().collect();
        if columns.len() * rows.len() > MOST_CELLS {
            let cells = rows.into_iter().flat_map(|row| row.cells);
            return cells.flat_map(|cell| cell.blocks).collect();
        }
        let place = |cell: &Cell| columns.binary_search(&cell.column).expect("its column");

        let titled = (rows.first())
            .is_some_and(|row| row.in_head || row.cells.iter().all(|cell| cell.title));
        let titles = if titled { rows[0].cells.len() } else { 0 };
        // Each column goes by its first cell under the titles.
        let mut aligns = vec![None; columns.len()];
        for cell in cells().skip(titles).chain(cells().take(titles)) {
            if cell.columns == 1 {
                aligns[place(cell)].get_or_insert(cell.align);
            }
        }
        let aligns = aligns.into_iter();
        let mut table = Table {
            columns: aligns
                .map(|align| align.flatten().unwrap_or(Align::Start))
                .collect(),
            ..Table::default()
        };
        for (at, row) in rows.into_iter().enumerate() {
            let titles = titled && at == 0;
            let mut laid = vec![TableCell::new(); columns.len()];
            for cell in row.cells {
                let place = place(&cell);
                laid[place] = match cell.title && !titles {
                    true => strengthened(cell.blocks),
                    false => cell.blocks,
                };
            }
            if !titles {
                table.rows.push(laid);
            } else if laid.iter().any(|title| !title.is_empty()) {
                table.titles = laid;
            }
        }
        let empty = table.titles.is_empty() && table.rows.is_empty();
        (!empty)
            .then_some(Block::Table(table))
            .into_iter()
            .collect()
    }

    /// Works out the column each cell starts in, past those that cells above it cover.
    fn place(&mut self) {
        // What cells above cover, from left to right, and for how many more rows.
        let mut covered: Vec<(Range<usize>, usize)> = Vec::new();
        let mut in_head = false;
        for row in &mut self.rows {
            // A cell covers none outside its part of the table.
            if mem::replace(&mut in_head, row.in_head) != row.in_head {
                covered.clear();
            }
            let mut from_above = covered.iter().map(|(columns, _)| columns).peekable();
            let mut started = Vec::new();
            let mut column = 0;
            for cell in &mut row.cells {
                while let Some(above) = from_above.next_if(|above| above.start <= column) {
                    column = column.max(above.end);
                }
                cell.column = column;
                column += cell.columns;
                if cell.rows > 1 {
                    started.push((cell.column..column, cell.rows));
                }
            }
            covered.extend(started);
            covered.retain_mut(|(_, rows)| {
                *rows -= 1;
                *rows > 0
            });
            covered.sort_by_key(|(columns, _)| columns.start);
        }
    }
}

/// `blocks` as those of a cell: the images, and what's between them as text. `code` is the document's.
pub(super) fn cell_blocks(blocks: Vec<Block>, code: &[Code]) -> TableCell {
    let mut cell = Vec::new();
    let mut between = Vec::new();
    for block in blocks {
        if let Block::Images(..) = block {
            let text = cell_text(mem::take(&mut between), code);
            cell.extend(text.into_paragraph());
            cell.push(block);
        } else {
            between.push(block);
        }
    }
    cell.extend(cell_text(between, code).into_paragraph());
    cell
}

fn strengthened(cell: TableCell) -> TableCell {
    let blocks = cell.into_iter().map(|block| match block {
        Block::Paragraph(text) => Block::Paragraph(text.strengthened()),
        Block::Images(images, text) => Block::Images(images, text.strengthened()),
        block => block,
    });
    blocks.collect()
}

/// What `blocks` say as one text, a line for each.
fn cell_text(blocks: Vec<Block>, code: &[Code]) -> Text {
    let texts = blocks.into_iter().map(|block| match block {
        Block::Paragraph(text) => text,
        Block::Heading(_, text) => text.strengthened(),
        Block::List { first, items } => {
            let items = items.into_iter().enumerate();
            let items = items.map(|(at, item)| item_text(first, at, item, code));
            joined(items, "\n")
        }
        Block::Quote(blocks) | Block::Alert(_, blocks) => cell_text(blocks, code),
        Block::Table(table) => {
            let rows = [table.titles].into_iter().chain(table.rows);
            let row = |cells: Vec<_>| cells.into_iter().map(|cell| cell_text(cell, code));
            joined(rows.map(|cells| joined(row(cells), " ")), "\n")
        }
        Block::Code(at) => {
            let style = Style {
                code: true,
                ..Style::default()
            };
            let mut text = Text::default();
            // Apart, so what's drawn around code goes around each line and they start alike.
            for line in code[at].text.split_inclusive('\n') {
                let code = line.trim_end_matches('\n');
                text.push(code, style, None);
                text.push(&line[code.len()..], Style::default(), None);
            }
            text
        }
        Block::Section {
            summary, blocks, ..
        } => joined([summary, cell_text(blocks, code)], "\n"),
        Block::Images(images, text) => {
            let named = images.into_iter().map(|Image { alt, address, .. }| {
                let alt = if alt.trim().is_empty() { "Image" } else { &alt };
                styled(alt, Style::default(), address.map(Link::Address).as_ref())
            });
            joined(named.chain([text]), " ")
        }
        Block::Rule => Text::default(),
    });
    joined(texts, "\n")
}

/// An item with its mark, which only lists have of their own.
fn item_text(first: Option<u64>, at: usize, item: Item, code: &[Code]) -> Text {
    let text = cell_text(item.blocks, code);
    if text.is_empty() {
        return text;
    }
    let mark = match (item.done, first) {
        (Some(true), _) => "[x]".into(),
        (Some(false), _) => "[ ]".into(),
        (None, Some(first)) => format!("{}.", first.saturating_add(at as u64)),
        (None, None) => "•".into(),
    };
    joined([styled(&mark, Style::default(), None), text], " ")
}

fn styled(text: &str, style: Style, link: Option<&Link>) -> Text {
    let mut styled = Text::default();
    styled.push(text, style, link);
    styled
}

/// The texts that say something, with `between` them.
fn joined(texts: impl IntoIterator<Item = Text>, between: &str) -> Text {
    let mut joined = Text::default();
    for text in texts.into_iter().filter(|text| !text.is_empty()) {
        if !joined.is_empty() {
            joined.push(between, Style::default(), None);
        }
        joined.append(&text);
    }
    joined
}
