//! Which of a file's changed lines have been read.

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

    pub fn is_done(&self) -> bool {
        self.done == self.read.len()
    }

    /// How many lines are read, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        (self.done, self.read.len())
    }
}
