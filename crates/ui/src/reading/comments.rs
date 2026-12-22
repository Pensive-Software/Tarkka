//! Every comment on the page: the threads others started and the ones you haven't sent, where
//! each is, and whether it goes in what's sent or copied.

use components::Said;
use model::{DiffLine, ReviewComment, ReviewPlace, ReviewThread};

use super::lines::{Lines, RowKind, Under};

/// Who a comment that isn't sent is from.
const YOU: &str = "You";

/// Names a comment while the page is open.
pub(crate) type CommentId = usize;

pub(super) struct Comment {
    pub id: CommentId,
    /// The file it's on, by its place in the list, if it's one of those being read.
    pub file: Option<usize>,
    pub thread: ReviewThread,
    pub unsent: bool,
    /// Whether it goes in what's sent or copied.
    pub included: bool,
    /// Whether it's open in the code.
    pub open: bool,
}

impl Comment {
    /// The first and last lines it's on, unless the code has changed since.
    pub fn lines(&self) -> Option<(DiffLine, DiffLine)> {
        match self.thread.place {
            ReviewPlace::Lines { first, last } => Some((first, last)),
            ReviewPlace::Outdated(_) => None,
        }
    }

    pub fn said(&self) -> impl Iterator<Item = Said> {
        self.thread.comments.iter().map(|comment| Said {
            author: comment.author.clone().into(),
            text: comment.text.clone().into(),
        })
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

#[derive(Default)]
pub(super) struct Comments {
    /// By id.
    all: Vec<Comment>,
    /// The same, in the order the page has them.
    order: Vec<CommentId>,
    next: CommentId,
}

impl Comments {
    pub fn get(&self, id: CommentId) -> Option<&Comment> {
        self.place(id).map(|at| &self.all[at])
    }

    pub fn get_mut(&mut self, id: CommentId) -> Option<&mut Comment> {
        self.place(id).map(|at| &mut self.all[at])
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
        path: std::path::PathBuf,
        (first, last): (DiffLine, DiffLine),
        text: String,
    ) -> CommentId {
        let thread = ReviewThread {
            path,
            place: ReviewPlace::Lines { first, last },
            comments: vec![ReviewComment {
                author: YOU.into(),
                text,
            }],
            resolved: false,
        };
        self.add(Some(file), thread, true, true)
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
        self.all.push(Comment {
            id,
            file,
            thread,
            unsent,
            included,
            open: unsent,
        });
        id
    }

    pub fn remove(&mut self, id: CommentId) -> Option<Comment> {
        Some(self.all.remove(self.place(id)?))
    }

    /// Puts back a comment that was removed.
    pub fn restore(&mut self, comment: Comment) {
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
        self.all
            .iter()
            .filter(|comment| comment.file == Some(file) && !comment.thread.resolved)
            .count()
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
