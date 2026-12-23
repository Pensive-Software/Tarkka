//! Which changed lines have been read, in each file and on the whole page.

use std::ops::Range;

use super::lines::Lines;

#[derive(Default)]
pub(super) struct Progress {
    read: Vec<bool>,
    /// How many of each file's changed lines are read.
    files: Vec<usize>,
    done: usize,
}

impl Progress {
    /// Nothing read yet of `lines`.
    pub fn new(lines: &Lines, files: usize) -> Self {
        Self {
            read: vec![false; lines.changed()],
            files: vec![0; files],
            done: 0,
        }
    }

    /// Marks changed line `line`, counted across every file, of `file` as read.
    pub fn read(&mut self, file: usize, line: usize) {
        if !std::mem::replace(&mut self.read[line], true) {
            self.files[file] += 1;
            self.done += 1;
        }
    }

    /// Forgets what was read of `file`, whose lines were `before` among all of them and are now
    /// `count` others.
    pub fn start_over(&mut self, file: usize, before: Range<usize>, count: usize) {
        let forgotten = self.read.splice(before, std::iter::repeat_n(false, count));
        self.done -= forgotten.filter(|read| *read).count();
        self.files[file] = 0;
    }

    pub fn is_read(&self, file: usize, lines: &Lines) -> bool {
        self.files[file] >= lines.changed_in(file).len()
    }

    /// How much of the page is read, from 0 to 1.
    pub fn share(&self) -> f32 {
        self.done as f32 / self.read.len().max(1) as f32
    }
}
