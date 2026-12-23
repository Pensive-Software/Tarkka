//! A changed file on the page: its lines as they show, with the unchanged ones that were opened.

use std::ops::Range;

use gpui::{App, Context, Entity, SharedString, Subscription};
use model::{
    DiffLine, Document, FileChange, FileStatus, LinesStamp, ReviewPlace, ReviewThread, conflicts,
};

use super::{
    ReadingView,
    lines::{Body, NoLines},
    progress::Progress,
};
use crate::editor;

/// How many unchanged lines show on each side of ones with a comment.
const AROUND_COMMENT: usize = 3;

/// A changed file to read.
pub(crate) struct ReadFile {
    pub change: FileChange,
    /// Both of its versions, or `None` for a file with no lines, such as an image.
    pub document: Option<Entity<Document>>,
    /// Why its versions couldn't be read, if they couldn't.
    pub failed: Option<SharedString>,
}

/// A file and what the page shows of it.
pub(super) struct PageFile {
    pub file: ReadFile,
    pub body: Body,
    /// Unchanged lines opened from its folds.
    pub revealed: Vec<Range<usize>>,
    pub lines_from: Option<LinesStamp>,
    pub progress: Progress,
    /// Lays the file out again when its document's lines change.
    _follows: Option<Subscription>,
}

impl PageFile {
    pub fn new(file: ReadFile, cx: &mut Context<ReadingView>) -> Self {
        let mut file = Self {
            _follows: follow(&file, cx),
            file,
            body: Body::Note(NoLines::Same),
            revealed: Vec::new(),
            lines_from: None,
            progress: Progress::default(),
        };
        file.update_body(cx);
        file.start_over();
        file
    }

    /// Takes `file`, which was read again, in place of the one it had.
    pub fn replace(&mut self, file: ReadFile, cx: &mut Context<ReadingView>) {
        self._follows = follow(&file, cx);
        self.file = file;
    }

    /// Forgets what was read of it.
    pub fn start_over(&mut self) {
        self.progress = Progress::new(self.body.changed());
    }

    /// Lays the file's lines out again, with what's revealed.
    pub fn update_body(&mut self, cx: &App) {
        if self.file.failed.is_some() {
            self.body = Body::Note(NoLines::Failed);
            return;
        }
        if self.file.change.is_conflicted() {
            let document = self.file.document.as_ref();
            let left = document.map_or(0, |it| conflicts(it.read(cx).text()).len());
            self.body = Body::Note(NoLines::Conflicts(left));
            return;
        }
        let Some(document) = &self.file.document else {
            self.body = Body::Note(NoLines::Binary);
            return;
        };
        let document = document.read(cx);
        self.lines_from = Some(document.lines_stamp());
        if document.diff().changes.is_empty() {
            self.body = Body::Note(match self.file.change.status() {
                FileStatus::Renamed => NoLines::Moved,
                FileStatus::Added | FileStatus::Untracked => NoLines::Empty,
                _ => NoLines::Same,
            });
            return;
        }
        // The rope's last line is empty when the text ends its lines, and isn't one to read.
        let text = document.text();
        let ends_empty = text.len_bytes() > 0 && text.line(text.len_lines() - 1).len_bytes() == 0;
        self.body = Body::Code(editor::rows(
            document.diff(),
            document.line_count() - usize::from(ends_empty),
            editor::Mode::Changes,
            &self.revealed,
            None,
            &[],
        ));
    }

    /// Opens the folds that hide the lines `thread` is on.
    pub fn reveal_thread(&mut self, thread: &ReviewThread, cx: &App) {
        let ReviewPlace::Lines { first, last } = thread.place else {
            return;
        };
        let (DiffLine::New(first), DiffLine::New(last)) = (first, last) else {
            return;
        };
        self.revealed
            .push(first.saturating_sub(AROUND_COMMENT)..last + 1 + AROUND_COMMENT);
        self.update_body(cx);
    }
}

/// Tells the page when the lines of `file`'s document change.
fn follow(file: &ReadFile, cx: &mut Context<ReadingView>) -> Option<Subscription> {
    let document = file.document.as_ref()?;
    Some(cx.observe(document, ReadingView::document_changed))
}
