//! Where the lines of a file went once its texts change.

use std::cell::OnceCell;

use model::{DiffLine, LineDiff, Rope, Texts};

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
