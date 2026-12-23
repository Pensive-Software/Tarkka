//! Gives one file other lines and leaves the rest of the page as it was: where the reader is,
//! what they've read and what they've written.

use gpui::{Context, Entity};
use model::Document;

use super::{ReadFile, ReadingView, picking::PickedBy};

impl ReadingView {
    /// Puts `read` in the place of the file with its path, as when that one was read again.
    pub fn replace_file(&mut self, read: ReadFile, cx: &mut Context<Self>) {
        let mut files = self.files.iter();
        let Some(file) = files.position(|file| file.file.change.path == read.change.path) else {
            return;
        };
        self.files[file].replace(read, cx);
        for thread in self.comments.shown_on(file) {
            self.files[file].reveal_thread(thread, cx);
        }
        self.lines_changed(file, cx);
    }

    /// Lays the file of `document` out again if its lines changed.
    pub(super) fn document_changed(&mut self, document: Entity<Document>, cx: &mut Context<Self>) {
        let mut files = self.files.iter();
        let file = files.position(|file| file.file.document.as_ref() == Some(&document));
        let stamp = document.read(cx).lines_stamp();
        if let Some(file) = file.filter(|&file| self.files[file].lines_from != Some(stamp)) {
            self.lines_changed(file, cx);
        }
        cx.notify();
    }

    /// Lays `file` out again now that its lines are others, none of which are read yet.
    fn lines_changed(&mut self, file: usize, cx: &mut Context<Self>) {
        let changes = &self.lines.changes;
        let reading = changes.get(self.current).map(|change| {
            let first = self.lines.changes_in(change.file).start;
            (change.file, self.current - first)
        });
        let measured = self.measured.is_some() && self.geometry.rows() > 0;
        let top = self.held.take().or_else(|| {
            let row = measured.then(|| self.geometry.row_at(self.scroll_top()))?;
            Some((row, self.scroll_top() - self.geometry.top(row)))
        });
        // Lines that come or go under the top of the page don't move it.
        let top = top.and_then(|(row, past)| {
            let above = self.lines.rows[row].file;
            (above > file).then(|| (above, row - self.lines.header(above), past))
        });

        self.update_file(file, cx);

        self.files[file].start_over();
        self.held = top.map(|(above, row, past)| (self.lines.header(above) + row, past));
        if let Some((of, nth)) = reading {
            let changes = self.lines.changes_in(of);
            self.current = changes.start + nth.min(changes.len().saturating_sub(1));
            if of == file && self.picked_by == PickedBy::Page && self.writing.is_none() {
                self.pick_change(self.current);
            }
        }
        // The new lines on screen wait their turn to count as read.
        self.reading = None;
        cx.notify();
    }
}
