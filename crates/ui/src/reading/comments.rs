//! Every comment on the page: the threads others started and the ones you haven't sent, where
//! each is, and whether it goes in what's sent or copied.

use std::{collections::BTreeSet, path::PathBuf, rc::Rc};

use components::{CodeLook, Part, Said};
use gpui::{App, Task};
use markdown::Document;
use model::{DiffLine, ReviewComment, ReviewPlace, ReviewThread, SavedComment, SavedPlace};

use super::{
    follow::Followed,
    lines::{Lines, RowKind, Under},
    page_file::PageFile,
};
use crate::written::{Replaced, Written};

/// Who a comment that isn't sent is from.
const YOU: &str = "You";

/// Names a comment while the page is open.
pub(crate) type CommentId = usize;

pub(super) struct Comment {
    pub id: CommentId,
    /// The file it's on, by its place in the list, if it's one of those being read.
    pub file: Option<usize>,
    pub thread: ReviewThread,
    /// The text of each of the thread's comments.
    pub written: Vec<Written>,
    pub coloring: Option<Coloring>,
    /// The parts of each that were opened or closed.
    turned: BTreeSet<(usize, Part)>,
    pub unsent: bool,
    /// Whether it goes in what's sent or copied.
    pub included: bool,
    /// Whether it's open in the code.
    pub open: bool,
    /// The code it was written on, for one that isn't sent.
    pub code: Option<Code>,
}

/// The lines a comment is on, and how they read as a diff, for once they're gone.
pub(super) struct Code {
    pub lines: Vec<DiffLine>,
    pub diff: String,
}

/// The work that colors a comment's code, which ends when it's dropped.
pub(super) struct Coloring {
    /// The lines its suggestions were compared with.
    pub replaced: Option<Replaced>,
    pub _task: Task<()>,
}

impl Comment {
    /// The first and last lines it's on, unless the code has changed since.
    pub fn lines(&self) -> Option<(DiffLine, DiffLine)> {
        match self.thread.place {
            ReviewPlace::Lines { first, last } => Some((first, last)),
            ReviewPlace::Outdated(_) => None,
        }
    }

    /// What to save of it.
    pub fn to_save(&self) -> SavedComment {
        SavedComment {
            path: self.thread.path.clone(),
            place: match (&self.code, &self.thread.place) {
                (Some(Code { lines, diff }), _) => SavedPlace::Lines {
                    lines: lines.clone(),
                    diff: diff.clone(),
                },
                (None, ReviewPlace::Outdated(diff)) => SavedPlace::Outdated(diff.clone()),
                (None, ReviewPlace::Lines { .. }) => SavedPlace::Outdated(String::new()),
            },
            text: self.text(),
            included: self.included,
        }
    }

    /// Goes where its file went, and its lines there. Once any of them changed, it's on old code. One
    /// that's sent stays where the forge has it.
    pub fn follow(&mut self, followed: &Followed, files: &mut [PageFile], cx: &App) {
        let Some(file) = self.file else {
            return;
        };
        self.file = followed.place(file);
        let Some(code) = &mut self.code else {
            return;
        };
        let Some(file) = self.file else {
            return self.outdate();
        };
        self.thread.path = files[file].file.change.path.clone();
        let Some(moves) = followed.moves(file) else {
            return;
        };
        let Some(lines) = moves.follow_all(&code.lines) else {
            return self.outdate();
        };
        if let (Some(&first), Some(&last)) = (lines.first(), lines.last()) {
            self.thread.place = ReviewPlace::Lines { first, last };
            let shows = |line| files[file].nearest(line, cx) == Some(line);
            if !(shows(first) && shows(last)) {
                files[file].reveal_place(&self.thread.place, cx);
            }
        }
        code.lines = lines;
    }

    /// Leaves its lines, which changed or went, for the code as it was.
    pub fn outdate(&mut self) {
        if let Some(code) = self.code.take() {
            self.thread.place = ReviewPlace::Outdated(code.diff);
        }
    }

    pub fn said(&self) -> impl Iterator<Item = Said> {
        let comments = self.thread.comments.iter().zip(&self.written).enumerate();
        comments.map(|(index, (comment, written))| {
            let turned = self.turned.iter().filter(|(of, _)| *of == index);
            Said::new(comment.author.clone(), written.document.clone())
                .look(written.look.clone())
                .turned(turned.map(|(_, part)| *part).collect())
        })
    }

    /// Opens or closes a part of the comment at `index` of the thread's.
    pub fn turn(&mut self, turned: (usize, Part)) {
        if !self.turned.remove(&turned) {
            self.turned.insert(turned);
        }
    }

    pub fn set_looks(&mut self, looks: Vec<(usize, Vec<CodeLook>)>) {
        for (index, look) in looks {
            self.written[index].look = Rc::from(look);
        }
    }

    /// All that's said in it, for changing it.
    pub fn text(&self) -> String {
        let texts: Vec<_> = (self.thread.comments.iter())
            .map(|comment| comment.text.as_str())
            .collect();
        texts.join("\n")
    }

    /// Whether `person` said any of it.
    pub fn is_by(&self, person: &str) -> bool {
        let mut comments = self.thread.comments.iter();
        comments.any(|comment| comment.author == person)
    }
}

/// A thread of one comment of yours.
fn by_you(path: PathBuf, place: ReviewPlace, text: String) -> ReviewThread {
    ReviewThread {
        path,
        place,
        comments: vec![ReviewComment {
            author: YOU.into(),
            text,
        }],
        resolved: false,
    }
}

#[derive(Default)]
pub(super) struct Comments {
    /// By id.
    all: Vec<Comment>,
    /// The same, in the order the page has them.
    order: Vec<CommentId>,
    /// Those to compare with the lines they're on and color, as they're new or those changed.
    uncolored: Vec<CommentId>,
    next: CommentId,
}

impl Comments {
    pub fn get(&self, id: CommentId) -> Option<&Comment> {
        self.place(id).map(|at| &self.all[at])
    }

    pub fn get_mut(&mut self, id: CommentId) -> Option<&mut Comment> {
        self.place(id).map(|at| &mut self.all[at])
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Comment> {
        self.all.iter_mut()
    }

    fn place(&self, id: CommentId) -> Option<usize> {
        self.all
            .binary_search_by_key(&id, |comment| comment.id)
            .ok()
    }

    /// Adds a thread others started, which goes in a copy unless it's resolved.
    pub fn add_thread(&mut self, file: Option<usize>, thread: ReviewThread) {
        let included = !thread.resolved;
        self.add(file, thread, false, included);
    }

    /// Adds `text` on `lines` of `file`, not sent yet.
    pub fn write(
        &mut self,
        file: usize,
        path: PathBuf,
        (first, last): (DiffLine, DiffLine),
        code: Option<Code>,
        text: String,
    ) -> CommentId {
        let place = ReviewPlace::Lines { first, last };
        let id = self.add(Some(file), by_you(path, place, text), true, true);
        self.all.last_mut().expect("it was just added").code = code;
        id
    }

    /// Puts `saved` back on `file`.
    pub fn put_back(&mut self, file: usize, saved: &SavedComment) {
        let (place, code) = match &saved.place {
            SavedPlace::Lines { lines, diff } => match (lines.first(), lines.last()) {
                (Some(&first), Some(&last)) => {
                    let (lines, diff) = (lines.clone(), diff.clone());
                    (
                        ReviewPlace::Lines { first, last },
                        Some(Code { lines, diff }),
                    )
                }
                _ => (ReviewPlace::Outdated(diff.clone()), None),
            },
            SavedPlace::Outdated(diff) => (ReviewPlace::Outdated(diff.clone()), None),
        };
        let thread = by_you(saved.path.clone(), place, saved.text.clone());
        let id = self.add(Some(file), thread, true, saved.included);
        self.get_mut(id).expect("it was just added").code = code;
    }

    fn add(
        &mut self,
        file: Option<usize>,
        thread: ReviewThread,
        unsent: bool,
        included: bool,
    ) -> CommentId {
        let id = self.next;
        self.next += 1;
        self.uncolored.push(id);
        let written = thread.comments.iter();
        let written = written.map(|comment| Written::new(Document::comment(&comment.text)));
        self.all.push(Comment {
            id,
            file,
            written: written.collect(),
            coloring: None,
            turned: BTreeSet::new(),
            thread,
            unsent,
            included,
            open: unsent,
            code: None,
        });
        id
    }

    /// The comments to color, which then count as colored.
    pub fn take_uncolored(&mut self) -> Vec<CommentId> {
        std::mem::take(&mut self.uncolored)
    }

    /// Has the comments on `file` compared with its lines again, once those changed or arrived.
    pub fn color_again(&mut self, file: usize) {
        let on_file = self.all.iter().filter(|comment| comment.file == Some(file));
        self.uncolored.extend(on_file.map(|comment| comment.id));
    }

    pub fn remove(&mut self, id: CommentId) -> Option<Comment> {
        Some(self.all.remove(self.place(id)?))
    }

    /// Puts back a comment that was removed.
    pub fn restore(&mut self, mut comment: Comment) {
        // Its lines may have changed since, or it was removed before it had its colors.
        comment.coloring = None;
        self.uncolored.push(comment.id);
        let at = self.all.partition_point(|other| other.id < comment.id);
        self.all.insert(at, comment);
    }

    /// Works out the order of the comments among `lines`, once either has changed.
    pub fn put_in_order(&mut self, lines: &Lines) {
        let mut comments: Vec<_> = self.all.iter().collect();
        comments.sort_by_cached_key(|comment| {
            let row = comment
                .file
                .zip(comment.lines())
                .and_then(|(file, (_, last))| lines.row_of(file, last));
            // Those with no lines to show go last, together with others on their file.
            (row.is_none(), row, comment.thread.path.clone(), comment.id)
        });
        self.order = comments.into_iter().map(|comment| comment.id).collect();
    }

    fn in_order(&self) -> impl Iterator<Item = &Comment> {
        self.order.iter().filter_map(|&id| self.get(id))
    }

    /// Those not sent, in the order the page has them.
    pub fn unsent(&self) -> impl Iterator<Item = &Comment> {
        self.in_order().filter(|comment| comment.unsent)
    }

    /// Those on the forge that aren't resolved, in the order the page has them.
    pub fn unresolved(&self) -> impl Iterator<Item = &Comment> {
        self.in_order()
            .filter(|comment| !comment.unsent && !comment.thread.resolved)
    }

    pub fn resolved(&self) -> impl Iterator<Item = &Comment> {
        self.in_order().filter(|comment| comment.thread.resolved)
    }

    /// How many on `file` are waiting for something: to be resolved, or to be sent.
    pub fn waiting_on(&self, file: usize) -> usize {
        let on_file = |comment: &&Comment| comment.file == Some(file) && !comment.thread.resolved;
        self.all.iter().filter(on_file).count()
    }

    /// The rows the page shows them in. Resolved ones are only in the list.
    pub fn rows(&self) -> impl Iterator<Item = Under> {
        self.all.iter().filter_map(|comment| {
            let (file, (_, line)) = comment.file.zip(comment.lines())?;
            (!comment.thread.resolved).then_some(Under {
                file,
                line,
                kind: RowKind::Comment(comment.id),
            })
        })
    }
}
