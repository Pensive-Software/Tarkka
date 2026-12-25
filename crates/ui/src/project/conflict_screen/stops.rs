//! Which conflict a step goes to, among every conflict of the files a merge stopped on.

/// A conflict, by which of the files it's in and which of that file's it is from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stop {
    pub file: usize,
    pub conflict: usize,
}

/// Every conflict in order, with whether each has its answers.
pub(super) struct Stops(Vec<(Stop, bool)>);

impl Stops {
    /// From whether each conflict of each file has its answers. A file that has none to answer
    /// one at a time, such as one a side deleted, counts as one.
    pub fn new(files: impl IntoIterator<Item = Vec<bool>>) -> Self {
        let files = files.into_iter().enumerate();
        let stops = files.flat_map(|(file, answered)| {
            let conflicts = answered.into_iter().enumerate();
            conflicts.map(move |(conflict, answered)| (Stop { file, conflict }, answered))
        });
        Self(stops.collect())
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    /// Where `stop` is among them all, counted from zero.
    pub fn position(&self, stop: Stop) -> Option<usize> {
        self.0.iter().position(|(it, _)| *it == stop)
    }

    /// The conflict to answer after the one `at`: one left in its file once it's answered itself,
    /// so none is left behind there, and otherwise the next one that waits, going round. That can
    /// be the same one, when it's the last. None once they're all answered.
    pub fn after(&self, at: Stop) -> Option<Stop> {
        let waits = |(_, answered): &&(Stop, bool)| !answered;
        let from = self.position(at)?;
        let left_here = (self.0.iter())
            .filter(|(stop, _)| stop.file == at.file && self.0[from].1)
            .find(waits);
        let round = self.0[from + 1..].iter().chain(&self.0[..=from]);
        left_here
            .or(round.into_iter().find(waits))
            .map(|(stop, _)| *stop)
    }

    /// The conflict before the one `at`, answered or not.
    pub fn before(&self, at: Stop) -> Option<Stop> {
        let before = self.position(at)?.checked_sub(1)?;
        Some(self.0[before].0)
    }

    /// The first conflict of `file` that waits, or its first when none does.
    pub fn first_in(&self, file: usize) -> Stop {
        let mut waiting = (self.0.iter()).filter(|(stop, answered)| stop.file == file && !answered);
        let first = Stop { file, conflict: 0 };
        waiting.next().map_or(first, |(stop, _)| *stop)
    }
}

#[cfg(test)]
mod tests;
