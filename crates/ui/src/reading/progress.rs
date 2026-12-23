//! Which of a file's changed lines have been read.

use std::ops::Range;

#[derive(Default)]
pub(super) struct Progress {
    read: Vec<bool>,
    done: usize,
}

impl Progress {
    /// Nothing read yet of `changed` lines.
    pub fn new(changed: usize) -> Self {
        Self {
            read: vec![false; changed],
            done: 0,
        }
    }

    /// Marks a changed line as read, by its place among the file's.
    pub fn read(&mut self, line: usize) {
        if !std::mem::replace(&mut self.read[line], true) {
            self.done += 1;
        }
    }

    /// The runs of lines that are read.
    pub fn read_lines(&self) -> Vec<Range<usize>> {
        let mut start = 0;
        let runs = self.read.chunk_by(|a, b| a == b).filter_map(|run| {
            let lines = start..start + run.len();
            start = lines.end;
            run[0].then_some(lines)
        });
        runs.collect()
    }

    /// Marks the `runs` as read, unless they were of another number of changed lines.
    pub fn read_runs(&mut self, runs: &[Range<usize>], changed: usize) {
        if self.read.len() == changed {
            let lines = runs.iter().cloned().flatten();
            for line in lines.filter(|&line| line < changed) {
                self.read(line);
            }
        }
    }

    pub fn is_done(&self) -> bool {
        self.done == self.read.len()
    }

    /// How many lines are read, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        (self.done, self.read.len())
    }
}

#[cfg(test)]
mod tests;
