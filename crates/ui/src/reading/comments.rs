//! Every comment on the page: the threads others started and the ones you haven't sent.

use std::{path::PathBuf, rc::Rc, time::SystemTime};

use components::{CodeLook, Said};
use gpui::{App, SharedString, Task};
use markdown::Document;
use model::{DiffLine, ForgeId, PendingId, ReviewComment, ReviewPlace, ReviewThread};

use super::{
    follow::Followed,
    lines::{Lines, RowKind, Under},
    page_file::PageFile,
    picking::Pick,
    saving::Saving,
    texts::Moves,
    thread_state::ThreadState,
    writing::Target,
};
use crate::{
    age::age_or_now,
    written::{Replaced, Written},
};

/// Who a comment that isn't sent is from.
const YOU: &str = "You";

/// Starts a thread with what you wrote.
pub(super) fn your_thread(path: PathBuf, place: ReviewPlace, text: String) -> ReviewThread {
    ReviewThread::local(path, place, vec![ReviewComment::local(YOU, text)])
}

/// Names a comment while the page is open.
pub(crate) type CommentId = usize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Unsent,
    OnForge,
}

pub(super) struct Comment {
    pub id: CommentId,
    /// The file it's on, by its place in the list, if it's one of those being read.
    pub file: Option<usize>,
    pub thread: ReviewThread,
    /// One for each of the thread's comments.
    pub written: Vec<Written>,
    pub coloring: Option<Coloring>,
    /// Set while it's new or its lines changed, until it's compared with them and colored.
    uncolored: bool,
    /// How its card in the code shows.
    pub state: ThreadState,
    pub status: Status,
    /// Whether it goes in what's sent or copied.
    pub included: bool,
    /// The code it was written on, for one that isn't sent.
    pub code: Option<Code>,
    /// What the pull request's review calls it, for one that isn't sent.
    pub pending: Option<PendingId>,
    pub saving: Saving,
    /// Why GitHub couldn't resolve the thread, or reopen it.
    pub not_resolved: Option<SharedString>,
    /// Whether it stays where it is once it's resolved, for one that was resolved or reopened here.
    pub stays: bool,
}

/// The lines a comment is on, and how they read as a diff, for once they're gone.
#[derive(Clone)]
pub(super) struct Code {
    pub lines: Vec<DiffLine>,
    pub diff: String,
}

/// Dropping it ends the work that colors a comment's code.
pub(super) struct Coloring {
    /// The lines its suggestions were compared with.
    pub replaced: Option<Replaced>,
    pub _task: Task<()>,
}

impl Comment {
    /// `None` once the code has changed since, and for one on the whole file.
    pub fn lines(&self) -> Option<(DiffLine, DiffLine)> {
        match self.thread.place {
            ReviewPlace::Lines { first, last } => Some((first, last)),
            ReviewPlace::File | ReviewPlace::Outdated(_) => None,
        }
    }

    /// Goes where its file went, and its lines there. Once any of them changed, it's on old code.
    /// One that's sent stays where the forge has it.
    pub fn follow(&mut self, followed: &Followed, files: &mut [PageFile], cx: &App) {
        let Some(file) = self.file else {
            return;
        };
        self.file = followed.place(file);
        let moves = self.file.and_then(|file| followed.moves(file));
        self.uncolored |= moves.is_some();
        if self.code.is_none() {
            return;
        }
        let Some(file) = self.file else {
            return self.outdate();
        };
        self.thread.path = files[file].file.change.path.clone();
        if let Some(moves) = moves {
            self.follow_lines(moves, &mut files[file], cx);
        }
    }

    /// Goes where its lines went in `file`, the one it's on.
    pub fn follow_lines(&mut self, moves: &Moves, file: &mut PageFile, cx: &App) {
        let Some(code) = &mut self.code else {
            return;
        };
        let Some(lines) = moves.follow_all(&code.lines) else {
            return self.outdate();
        };
        if let (Some(&first), Some(&last)) = (lines.first(), lines.last()) {
            self.thread.place = ReviewPlace::Lines { first, last };
            let shows = |line| file.nearest(line, cx) == Some(line);
            if !(shows(first) && shows(last)) {
                file.reveal_place(&self.thread.place, cx);
            }
        }
        code.lines = lines;
    }

    /// Its lines changed or went, so it keeps the code as it was.
    pub fn outdate(&mut self) {
        if let Some(code) = self.code.take() {
            self.thread.place = ReviewPlace::Outdated(code.diff);
        }
    }

    pub fn said(&self) -> impl Iterator<Item = Said> {
        let comments = self.thread.comments.iter().zip(&self.written).enumerate();
        comments.map(|(index, (comment, written))| {
            let author = match self.status {
                Status::Unsent => YOU.into(),
                Status::OnForge => comment.author.clone(),
            };
            let said = self.state.said(index, author, written);
            match &comment.on_forge {
                _ if self.status == Status::Unsent => said,
                Some(known) if known.pending => said.age("Not sent"),
                None if matches!(self.saving, Saving::Slow) => said.age("Sending"),
                Some(known) if self.just_sent(&known.id) => said.success("Reply sent"),
                _ => said,
            }
        })
    }

    fn just_sent(&self, id: &ForgeId) -> bool {
        matches!(&self.saving, Saving::ReplySent { reply, .. } if reply == id)
    }

    /// The same with how long before `now` each was said, where the forge knows it.
    pub fn said_by(&self, now: SystemTime) -> impl Iterator<Item = Said> {
        let comments = self.thread.comments.iter().zip(self.said());
        comments.map(move |(comment, said)| match &comment.on_forge {
            Some(known) if !known.pending => said.age(age_or_now(now, known.at)),
            _ => said,
        })
    }

    /// Whether it's one of your own to change. One that has more than that isn't, since only
    /// `text` tells its comments apart.
    pub fn is_one(&self) -> bool {
        self.status == Status::Unsent && self.thread.comments.len() == 1
    }

    /// Where the box to change it goes. `None` on old code.
    pub fn target(&self) -> Option<Target> {
        let file = self.file?;
        match self.lines() {
            Some((from, to)) => Some(Target::Lines(Pick { file, from, to })),
            None => self.is_on_file().then_some(Target::File(file)),
        }
    }

    /// Whether it's only in the list, folded away with the others that are resolved.
    pub fn is_folded_away(&self) -> bool {
        self.thread.resolved && !self.stays
    }

    pub fn is_on_file(&self) -> bool {
        self.thread.place == ReviewPlace::File
    }

    /// The row it goes under. `None` when its lines don't show.
    pub fn row(&self, lines: &Lines) -> Option<usize> {
        let file = self.file?;
        if self.is_on_file() {
            return Some(lines.header(file));
        }
        let (_, last) = self.lines()?;
        lines.row_of(file, last)
    }

    pub fn set_looks(&mut self, looks: Vec<(usize, Vec<CodeLook>)>) {
        for (index, look) in looks {
            self.written[index].look = Rc::from(look);
        }
    }

    pub fn text(&self) -> String {
        text_of(&self.thread)
    }
}

pub(super) fn text_of(thread: &ReviewThread) -> String {
    let texts = thread.comments.iter().map(|comment| comment.text.as_str());
    texts.collect::<Vec<_>>().join("\n")
}

#[derive(Default)]
pub(super) struct Comments {
    /// By id.
    all: Vec<Comment>,
    /// In the order the page has them.
    order: Vec<CommentId>,
    next: CommentId,
    /// What the address of a number such as `#12` starts with, when it's known.
    pub issues: Option<String>,
}

impl Comments {
    pub fn get(&self, id: CommentId) -> Option<&Comment> {
        self.place(id).map(|at| &self.all[at])
    }

    pub fn get_mut(&mut self, id: CommentId) -> Option<&mut Comment> {
        self.place(id).map(|at| &mut self.all[at])
    }

    pub fn on_forge(&self, id: &ForgeId) -> Option<&Comment> {
        let known = |comment: &&Comment| {
            let on_forge = comment.thread.on_forge.as_ref();
            comment.status == Status::OnForge && on_forge.is_some_and(|it| it.id == *id)
        };
        self.all.iter().find(known)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Comment> {
        self.all.iter_mut()
    }

    fn place(&self, id: CommentId) -> Option<usize> {
        self.all
            .binary_search_by_key(&id, |comment| comment.id)
            .ok()
    }

    pub fn pending(&self, id: PendingId) -> Option<&Comment> {
        self.all.iter().find(|comment| comment.pending == Some(id))
    }

    /// Removes the ones that are `gone` from the review. Returns whether any was.
    pub fn remove_pending(&mut self, gone: impl Fn(PendingId) -> bool) -> bool {
        let before = self.all.len();
        self.all
            .retain(|comment| !comment.pending.is_some_and(&gone));
        self.all.len() < before
    }

    /// Removes the threads that are `gone` from the forge. Returns whether any was.
    pub fn remove_threads(&mut self, gone: impl Fn(&ForgeId) -> bool) -> bool {
        let before = self.all.len();
        self.all.retain(|comment| {
            let on_forge = comment.thread.on_forge.as_ref();
            comment.status == Status::Unsent || !on_forge.is_some_and(|it| gone(&it.id))
        });
        self.all.len() < before
    }

    /// Replaces what the comment `id` says with `thread`, and moves it to `file` if the page has that
    /// file. An open comment stays open, and a closed one closed.
    pub fn update_thread(&mut self, id: CommentId, file: Option<usize>, thread: ReviewThread) {
        let Some(mut comment) = self.remove(id) else {
            return;
        };
        if comment.thread.resolved != thread.resolved {
            comment.included = !thread.resolved;
        }
        comment.file = file.or(comment.file);
        comment.written = self.read(&thread);
        comment.thread = thread;
        comment.state.rewritten();
        self.restore(comment);
    }

    /// A copy includes the thread unless it's resolved.
    pub fn add_thread(&mut self, file: Option<usize>, thread: ReviewThread) {
        let included = !thread.resolved;
        self.add(file, thread, Status::OnForge, included);
    }

    /// The comment isn't sent yet.
    pub fn write(
        &mut self,
        file: usize,
        path: PathBuf,
        place: ReviewPlace,
        code: Option<Code>,
        text: String,
    ) -> CommentId {
        let comment = self.add_unsent(Some(file), your_thread(path, place, text), true);
        comment.code = code;
        comment.id
    }

    /// Puts `was` back with other words or in another place.
    pub fn rewrite(
        &mut self,
        mut was: Comment,
        file: Option<usize>,
        place: ReviewPlace,
        code: Option<Code>,
        text: String,
    ) {
        was.file = file;
        was.thread.place = place;
        was.code = code;
        if let Some(comment) = was.thread.comments.first_mut() {
            comment.text = text;
        }
        was.written = self.read(&was.thread);
        was.state.rewritten();
        self.restore(was);
    }

    fn read(&self, thread: &ReviewThread) -> Vec<Written> {
        let comments = thread.comments.iter();
        let documents = comments.map(|comment| match &self.issues {
            Some(issues) => Document::comment_in(&comment.text, issues),
            None => Document::comment(&comment.text),
        });
        documents.map(Written::new).collect()
    }

    pub fn add_unsent(
        &mut self,
        file: Option<usize>,
        thread: ReviewThread,
        included: bool,
    ) -> &mut Comment {
        self.add(file, thread, Status::Unsent, included)
    }

    fn add(
        &mut self,
        file: Option<usize>,
        thread: ReviewThread,
        status: Status,
        included: bool,
    ) -> &mut Comment {
        let id = self.next;
        self.next += 1;
        let written = self.read(&thread);
        let open = status == Status::Unsent || thread.place == ReviewPlace::File;
        self.all.push(Comment {
            id,
            file,
            written,
            coloring: None,
            uncolored: true,
            state: ThreadState::new(open),
            thread,
            status,
            included,
            code: None,
            pending: None,
            saving: Saving::default(),
            not_resolved: None,
            stays: false,
        });
        self.all.last_mut().expect("it was just added")
    }

    /// The comments count as colored from then on.
    pub fn take_uncolored(&mut self) -> Vec<CommentId> {
        let all = self.all.iter_mut();
        let uncolored = all.filter_map(|it| std::mem::take(&mut it.uncolored).then_some(it.id));
        uncolored.collect()
    }

    pub fn remove(&mut self, id: CommentId) -> Option<Comment> {
        Some(self.all.remove(self.place(id)?))
    }

    pub fn restore(&mut self, mut comment: Comment) {
        // Its lines may have changed since, or it was removed before it had its colors.
        comment.coloring = None;
        comment.uncolored = true;
        let at = self.all.partition_point(|other| other.id < comment.id);
        self.all.insert(at, comment);
    }

    pub fn put_in_order(&mut self, lines: &Lines) {
        let mut comments: Vec<_> = self.all.iter().collect();
        comments.sort_by_cached_key(|comment| {
            let row = comment.row(lines);
            // Those with no lines to show go last, together with others on their file.
            (row.is_none(), row, comment.thread.path.clone(), comment.id)
        });
        self.order = comments.into_iter().map(|comment| comment.id).collect();
    }

    fn in_order(&self) -> impl Iterator<Item = &Comment> {
        self.order.iter().filter_map(|&id| self.get(id))
    }

    /// In the order the page has them.
    pub fn unsent(&self) -> impl Iterator<Item = &Comment> {
        self.in_order()
            .filter(|comment| comment.status == Status::Unsent)
    }

    /// In the order the page has them. Leaves out the ones that aren't sent.
    pub fn unresolved(&self) -> impl Iterator<Item = &Comment> {
        self.in_order()
            .filter(|comment| comment.status == Status::OnForge && !comment.thread.resolved)
    }

    /// The threads of the forge that aren't folded away, in the order the page has them.
    pub fn threads(&self) -> impl Iterator<Item = &Comment> {
        self.in_order()
            .filter(|comment| comment.status == Status::OnForge && !comment.is_folded_away())
    }

    pub fn folded_away(&self) -> impl Iterator<Item = &Comment> {
        self.in_order().filter(|comment| comment.is_folded_away())
    }

    /// Counts those waiting to be resolved or sent.
    pub fn waiting_on(&self, file: usize) -> usize {
        let on_file = |comment: &&Comment| comment.file == Some(file) && !comment.thread.resolved;
        self.all.iter().filter(on_file).count()
    }

    /// Leaves out those that are only in the list.
    pub fn rows(&self) -> impl Iterator<Item = Under> {
        self.all.iter().filter_map(|comment| {
            let line = comment.lines().map(|(_, last)| last);
            let shows = !comment.is_folded_away() && (line.is_some() || comment.is_on_file());
            shows.then_some(Under {
                file: comment.file?,
                line,
                kind: RowKind::Comment(comment.id),
            })
        })
    }
}
