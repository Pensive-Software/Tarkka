//! The tickets someone has picked.

#[derive(Clone, Debug)]
pub struct Line {
    pub ticket: String,
    pub count: u64,
    pub cents_each: u64,
}

#[derive(Clone, Debug)]
pub struct Order {
    pub id: u64,
    pub lines: Vec<Line>,
}

impl Order {
    pub fn total_cents(&self) -> u64 {
        (self.lines.iter())
            .map(|line| line.count * line.cents_each)
            .sum()
    }
}
