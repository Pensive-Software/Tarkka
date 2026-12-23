//! Both texts of a file as the page last laid it out, and where their lines went once it changes.

use std::cell::OnceCell;

use model::{DiffLine, Document, LineDiff, Rope};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Texts {
    old: Rope,
    new: Rope,
}

impl Texts {
    pub fn of(document: &Document) -> Self {
        Self {
            old: document.base_snapshot().rope().clone(),
            new: document.text().clone(),
        }
    }

    /// A line without its line ending.
    pub fn line(&self, line: DiffLine) -> String {
        let line = match line {
            DiffLine::Old(line) => self.old.get_line(line),
            DiffLine::New(line) => self.new.get_line(line),
        };
        let line = line.map(|line| line.to_string()).unwrap_or_default();
        line.trim_end_matches(['\r', '\n']).to_string()
    }
}

/// Where the lines of a file went when its texts changed. Compares them once something asks.
#[derive(Default)]
pub(super) struct Moves {
    from: Texts,
    to: Texts,
    old: OnceCell<LineDiff>,
    new: OnceCell<LineDiff>,
}

impl Moves {
    pub fn new(from: Texts, to: Texts) -> Self {
        Self {
            from,
            to,
            ..Self::default()
        }
    }

    /// Where `line` is now, or where what replaced it starts.
    pub fn follow(&self, line: DiffLine) -> Result<DiffLine, DiffLine> {
        let compare = |from: &Rope, to: &Rope| LineDiff::new(&from.to_string(), &to.to_string());
        let (moves, line, side): (_, _, fn(usize) -> DiffLine) = match line {
            DiffLine::Old(line) => (
                (self.old).get_or_init(|| compare(&self.from.old, &self.to.old)),
                line,
                DiffLine::Old,
            ),
            DiffLine::New(line) => (
                (self.new).get_or_init(|| compare(&self.from.new, &self.to.new)),
                line,
                DiffLine::New,
            ),
        };
        moves.follow(line).map(side).map_err(side)
    }

    /// Where `lines` are now, if they're all still there with nothing new between them.
    pub fn follow_all(&self, lines: &[DiffLine]) -> Option<Vec<DiffLine>> {
        let now: Vec<_> = (lines.iter())
            .map(|&line| self.follow(line).ok())
            .collect::<Option<_>>()?;
        let apart = |pair: &[DiffLine]| match pair {
            [DiffLine::Old(a), DiffLine::Old(b)] | [DiffLine::New(a), DiffLine::New(b)] => {
                Some(b - a)
            }
            _ => None,
        };
        let together = lines.windows(2).map(apart).eq(now.windows(2).map(apart));
        together.then_some(now)
    }
}
