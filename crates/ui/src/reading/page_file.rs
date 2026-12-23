//! A changed file on the page: its lines as they show, with the unchanged ones that were opened,
//! and which of them have been read.

use std::{cell::OnceCell, ops::Range, path::PathBuf};

use gpui::{App, Context, Entity, SharedString, Subscription};
use model::{
    DiffLine, Document, FileChange, FileStatus, LinesStamp, Load, Opened, ReviewPlace, SavedFile,
    Texts, conflicts,
};

use super::{
    ReadingView,
    lines::{Body, NoLines, diff_line},
    moves::Moves,
    progress::Progress,
};
use crate::editor;

/// How many unchanged lines show on each side of ones with a comment.
const AROUND_COMMENT: usize = 3;

/// A changed file to read.
#[derive(Clone)]
pub(crate) struct ReadFile {
    pub change: FileChange,
    /// Both of its versions, or `None` for a file with no lines, such as an image.
    pub document: Option<Entity<Document>>,
    /// Why its versions couldn't be read, if they couldn't.
    pub failed: Option<SharedString>,
}

impl ReadFile {
    /// `change`, with how opening it went.
    pub fn new(change: FileChange, opened: Load<Opened>) -> Self {
        Self {
            change,
            document: opened.document().cloned(),
            failed: match opened {
                Load::Failed(why) => Some(why),
                Load::Ready(_) | Load::Loading => None,
            },
        }
    }
}

/// A file and what the page shows of it.
pub(super) struct PageFile {
    pub file: ReadFile,
    /// Whether it's the file as it was saved, so any file it's given is another one.
    stands_in: bool,
    pub body: Body,
    /// Unchanged lines opened from its folds.
    pub revealed: Vec<Range<usize>>,
    /// The document's lines when the page last followed it.
    lines_from: Option<LinesStamp>,
    /// What `body` was laid out from. Kept while something blocks the file, to find its lines
    /// again after.
    pub texts: Option<Texts>,
    /// The [`Texts::id`] of those, once something asks.
    texts_id: OnceCell<String>,
    pub progress: Progress,
    /// Lays the file out again when its document's lines change.
    _follows: Option<Subscription>,
}

impl PageFile {
    pub fn new(file: ReadFile, cx: &mut Context<ReadingView>) -> Self {
        let mut file = Self {
            _follows: follow(&file, cx),
            lines_from: stamp(&file, cx),
            file,
            stands_in: false,
            body: Body::Note(NoLines::Same),
            revealed: Vec::new(),
            texts: None,
            texts_id: OnceCell::new(),
            progress: Progress::default(),
        };
        file.texts = file.read_texts(cx);
        file.update_body(cx);
        file.progress = Progress::new(file.body.changed());
        file
    }

    /// The file at `path` as it was when it was saved, with those `texts`, for the file it is now
    /// to take the place of.
    pub fn saved(path: PathBuf, texts: Option<Texts>) -> Self {
        Self {
            file: ReadFile {
                change: FileChange {
                    path,
                    renamed_from: None,
                    index: None,
                    worktree: None,
                    added: 0,
                    removed: 0,
                    symbols: Vec::new(),
                },
                document: None,
                failed: None,
            },
            stands_in: true,
            body: Body::Note(NoLines::Same),
            revealed: Vec::new(),
            lines_from: None,
            texts,
            texts_id: OnceCell::new(),
            progress: Progress::default(),
            _follows: None,
        }
    }

    /// What to save of it: which of its lines were read, and its texts if it's `commented` on.
    pub fn to_save(&self, commented: bool) -> Option<SavedFile> {
        let texts = self.texts.as_ref()?;
        let read = self.progress.read_lines();
        (commented || !read.is_empty()).then(|| SavedFile {
            path: self.file.change.path.clone(),
            id: self.texts_id.get_or_init(|| texts.id()).clone(),
            changed: self.progress.count().1,
            read,
            texts: commented.then(|| texts.clone()),
        })
    }

    /// Goes on from `was`, which had the texts that the lines at `at` have. They're others once
    /// those aren't the lines on the page.
    pub fn read_before(&mut self, was: &SavedFile, at: LinesStamp) {
        if self.lines_from == Some(at) {
            self.texts_id = OnceCell::from(was.id.clone());
            self.progress.read_runs(&was.read, was.changed);
        }
    }

    /// Takes `file` in place of the one it had and lays its lines out again if they're others,
    /// none of which are read then. Gives where they went.
    pub fn update(&mut self, file: ReadFile, cx: &mut Context<ReadingView>) -> Option<Moves> {
        let was = std::mem::replace(&mut self.file, file);
        if self.file.document != was.document {
            self._follows = follow(&self.file, cx);
        }
        let lines_from = stamp(&self.file, cx);
        let same_lines = std::mem::replace(&mut self.lines_from, lines_from) == lines_from;
        let same = !std::mem::take(&mut self.stands_in)
            && self.file.document == was.document
            && same_lines
            && self.file.failed == was.failed
            && self.file.change.status() == was.change.status();
        if same {
            return None;
        }
        let texts = self.read_texts(cx);
        let same_texts = self.texts == texts;
        let moves = match (self.texts.clone(), &texts) {
            (Some(from), Some(to)) if !same_texts => Moves::new(from, to.clone()),
            _ => Moves::default(),
        };
        if texts.is_some() && !same_texts {
            self.texts = texts;
            self.texts_id = OnceCell::new();
        }
        for lines in &mut self.revealed {
            let near = |line| match moves.follow(DiffLine::New(line)) {
                Ok(DiffLine::New(line)) | Err(DiffLine::New(line)) => line,
                _ => line,
            };
            *lines = near(lines.start)..near(lines.end.saturating_sub(1)) + 1;
        }
        self.update_body(cx);
        let changed = self.body.changed();
        if !same_texts || changed != self.progress.count().1 {
            self.progress = Progress::new(changed);
        }
        Some(moves)
    }

    /// Both texts, unless something is in the way of reading its changes.
    fn read_texts(&self, cx: &App) -> Option<Texts> {
        let document = self.file.document.as_ref()?;
        let blocked = self.file.failed.is_some() || self.file.change.is_conflicted();
        (!blocked).then(|| document.read(cx).texts())
    }

    /// Whether what shows is all there is to it: nothing blocks it, and its diff isn't still being
    /// worked out.
    pub fn is_settled(&self, cx: &App) -> bool {
        let document = self.file.document.as_ref();
        let blocked = self.body.no_lines().is_some_and(NoLines::blocks);
        !blocked && document.is_none_or(|document| document.read(cx).is_diff_current())
    }

    /// The line `line` is now: an old one that isn't removed any more is in the new text.
    pub fn now(&self, line: DiffLine, cx: &App) -> DiffLine {
        let DiffLine::Old(old) = line else {
            return line;
        };
        let document = self.file.document.as_ref();
        let kept = document.and_then(|document| document.read(cx).diff().follow(old).ok());
        kept.map_or(line, DiffLine::New)
    }

    /// The line that shows closest to `line`, from it on if there is one.
    pub fn nearest(&self, line: DiffLine, cx: &App) -> Option<DiffLine> {
        let Body::Code(rows) = &self.body else {
            return None;
        };
        let line = self.now(line, cx);
        let lines = || rows.iter().filter_map(diff_line);
        let mut from = lines().filter(|shown| match (shown, line) {
            (DiffLine::Old(shown), DiffLine::Old(line))
            | (DiffLine::New(shown), DiffLine::New(line)) => *shown >= line,
            _ => false,
        });
        from.next().or_else(|| lines().next_back())
    }

    /// Lays the file's lines out again, with what's revealed.
    pub fn update_body(&mut self, cx: &App) {
        let document = self.file.document.as_ref();
        if self.file.failed.is_some() {
            self.body = Body::Note(NoLines::Failed);
            return;
        }
        if self.file.change.is_conflicted() {
            let left = document.map_or(0, |it| conflicts(it.read(cx).text()).len());
            self.body = Body::Note(NoLines::Conflicts(left));
            return;
        }
        let Some(document) = document else {
            self.body = Body::Note(NoLines::Binary);
            return;
        };
        let document = document.read(cx);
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

    /// Opens the folds that hide the lines `place` is on.
    pub fn reveal_place(&mut self, place: &ReviewPlace, cx: &App) {
        let ReviewPlace::Lines { first, last } = *place else {
            return;
        };
        let (DiffLine::New(from), DiffLine::New(to)) = (first, last) else {
            return;
        };
        let lines = from.saturating_sub(AROUND_COMMENT)..to + 1 + AROUND_COMMENT;
        self.revealed.push(lines);
        self.update_body(cx);
    }
}

fn stamp(file: &ReadFile, cx: &App) -> Option<LinesStamp> {
    let document = file.document.as_ref()?;
    Some(document.read(cx).lines_stamp())
}

/// Tells the page when the lines of `file`'s document change.
fn follow(file: &ReadFile, cx: &mut Context<ReadingView>) -> Option<Subscription> {
    let document = file.document.as_ref()?;
    Some(cx.observe(document, ReadingView::document_changed))
}
