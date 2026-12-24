//! What the list of comments does: which it shows, stepping through them and ticking them.

mod open_comment;
mod panel;
mod rows;
mod sending;

use std::{cell::Cell, rc::Rc};

use gpui::{Bounds, Context, Pixels, SharedString, Task, Window};

use super::{
    GoToLines, ReadingView, ToggleIncluded,
    comments::{Comment, CommentId},
    picking::{Pick, PickedBy},
    step_bar::{Along, count_of},
};
use components::SmoothScroll;

/// What a copy button copies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Copying {
    Included,
    Open,
}

/// Where the page was before the list opened, to go back to.
pub(super) struct Home {
    pub current: usize,
    pub pick: Option<Pick>,
    picked_by: PickedBy,
    /// The row at the top, and how far past it the page was.
    pub top: Option<(usize, Pixels)>,
}

#[derive(Default)]
pub(super) struct CommentsList {
    pub home: Option<Home>,
    /// Whether it shows the ones on the forge rather than the ones not sent.
    sent: bool,
    /// Shows only the threads this person is in.
    person: Option<SharedString>,
    chosen: Option<CommentId>,
    resolved_open: bool,
    prompt_open: bool,
    scroll: Option<SmoothScroll>,
    prompt_scroll: Option<SmoothScroll>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The open comment and how tall it was drawn. Every other row's height is known.
    open_height: Rc<Cell<Option<(CommentId, Pixels)>>>,
    /// Whether to bring the open comment into view once its height is known.
    reveal: bool,
    copied: Option<(Copying, Task<()>)>,
}

impl CommentsList {
    pub fn is_open(&self) -> bool {
        self.home.is_some()
    }

    pub fn chosen(&self) -> Option<CommentId> {
        self.chosen
    }

    /// Scrolls what it shows, which is the comments or the prompt made of them.
    pub fn shown_scroll(&mut self) -> SmoothScroll {
        match self.prompt_open {
            true => self.prompt_scroll(),
            false => self.scroll(),
        }
    }

    fn scroll(&mut self) -> SmoothScroll {
        self.scroll.get_or_insert_with(SmoothScroll::new).clone()
    }

    fn prompt_scroll(&mut self) -> SmoothScroll {
        self.prompt_scroll
            .get_or_insert_with(SmoothScroll::new)
            .clone()
    }
}

impl ReadingView {
    /// Whether the list shows the forge's comments, which only a pull request has.
    fn lists_sent(&self) -> bool {
        self.comment_list.sent && self.subject.number().is_some()
    }

    /// The comments listed, in order: the resolved ones last, when they show.
    fn listed(&self) -> Vec<&Comment> {
        if !self.lists_sent() {
            return self.comments.unsent().collect();
        }
        let resolved = self
            .comments
            .resolved()
            .filter(|_| self.comment_list.resolved_open);
        let listed = self.comments.unresolved().chain(resolved);
        listed
            .filter(|comment| self.is_by_person(comment))
            .collect()
    }

    /// Whether `comment` is by the person whose threads show, if it's only one's.
    fn is_by_person(&self, comment: &Comment) -> bool {
        let person = self.comment_list.person.as_ref();
        person.is_none_or(|person| comment.is_by(person))
    }

    fn listed_ids(&self) -> Vec<CommentId> {
        self.listed().iter().map(|comment| comment.id).collect()
    }

    /// The listed comments that go in what's sent or copied, resolved ones too once they're
    /// ticked, even while they don't show.
    fn included(&self) -> Vec<&Comment> {
        if !self.lists_sent() {
            let unsent = self.comments.unsent();
            return unsent.filter(|comment| comment.included).collect();
        }
        let sent = self.comments.unresolved().chain(self.comments.resolved());
        sent.filter(|comment| comment.included && self.is_by_person(comment))
            .collect()
    }

    /// How many comments are waiting to be sent or resolved.
    pub(super) fn waiting(&self) -> usize {
        let sent = match self.subject.number() {
            Some(_) => self.comments.unresolved().count(),
            None => 0,
        };
        self.comments.unsent().count() + sent
    }

    pub(super) fn toggle_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            self.close_comments(true, window, cx);
        } else {
            let sent = self.comments.unsent().next().is_none();
            self.open_comments(sent, cx);
        }
        window.focus(&self.focus_handle, cx);
    }

    /// Opens the list on the forge's comments when `sent`, or on yours.
    pub(super) fn open_comments(&mut self, sent: bool, cx: &mut Context<Self>) {
        self.keys_open = false;
        let top = self.top();
        let list = &mut self.comment_list;
        list.sent = sent;
        list.chosen = None;
        if list.home.is_none() {
            list.home = Some(Home {
                current: self.current,
                pick: self.pick,
                picked_by: self.picked_by,
                top,
            });
        }
        cx.notify();
    }

    /// Opens the list on the threads `person` is in, as from their name in a list of reviews.
    pub(crate) fn open_comments_by(
        &mut self,
        person: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.comment_list.person = Some(person.into());
        self.open_comments(true, cx);
    }

    /// Closes the list, going `back` to where the page was before it opened.
    pub(super) fn close_comments(&mut self, back: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(home) = self.comment_list.home.take() else {
            return;
        };
        let moved = self.comment_list.chosen.take().is_some();
        self.comment_list.person = None;
        if back && moved {
            self.set_current(home.current, cx);
            self.pick = home.pick;
            self.picked_by = home.picked_by;
            if let Some((row, past)) = home.top {
                self.measure(window, cx);
                self.glide(self.geometry.top(row) + past, window, cx);
            }
        }
        cx.notify();
    }

    /// Goes `by` comments on, or out of the list from before the first.
    pub(super) fn step_comment(&mut self, by: isize, window: &Window, cx: &mut Context<Self>) {
        let ids = self.listed_ids();
        let here = ids
            .iter()
            .position(|id| self.comment_list.chosen == Some(*id));
        let next = here.map_or(-1, |here| here as isize) + by;
        if next < -1 {
            return self.close_comments(true, window, cx);
        }
        match usize::try_from(next) {
            Err(_) => self.choose_comment(None, window, cx),
            Ok(next) => {
                if let Some(&id) = ids.get(next) {
                    self.choose_comment(Some(id), window, cx);
                }
            }
        }
    }

    /// While the list is open, what the step bar says.
    pub(super) fn comment_steps(&self) -> Option<Along> {
        if !self.comment_list.is_open() {
            return None;
        }
        let ids = self.listed_ids();
        let chosen = self.comment_list.chosen;
        let here = ids.iter().position(|id| chosen == Some(*id));
        let next = here.map_or(0, |here| here + 1);
        let more = next < ids.len();
        let (label, short) = match (ids.is_empty(), more, here) {
            (true, ..) => ("No comments", "None"),
            (_, false, _) => ("Last comment", "Last"),
            (_, true, None) => ("First comment", "First"),
            (_, true, Some(_)) => ("Next comment", "Next"),
        };
        Some(Along {
            label: label.into(),
            short,
            count: match here {
                Some(here) => count_of(here, ids.len()),
                None => [format!("{} in all", ids.len()), ids.len().to_string()],
            },
            back: true,
            more,
        })
    }

    /// Opens a comment in the list and brings its lines into view beside it.
    fn choose_comment(&mut self, id: Option<CommentId>, window: &Window, cx: &mut Context<Self>) {
        let list = &mut self.comment_list;
        list.chosen = id;
        list.prompt_open = false;
        list.reveal = id.is_some();
        let comment = id.and_then(|id| self.comments.get(id));
        let place = comment.and_then(|comment| comment.file.zip(comment.lines()));
        if let Some((file, (from, to))) = place
            && self.is_measured(window, cx)
        {
            self.pick = Some(Pick { file, from, to });
            self.picked_by = PickedBy::List;
            if let Some(rows) = self.picked_rows() {
                let changes = &self.lines.changes;
                let change = changes
                    .iter()
                    .rposition(|change| change.file == file && change.rows.start <= *rows.end());
                let landing = self.steps(window, cx).landing_at(file, *rows.start());
                self.set_current(change.unwrap_or(self.lines.changes_in(file).start), cx);
                self.glide(landing, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn go_to_lines(
        &mut self,
        _: &GoToLines,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = self.comment_list.chosen;
        let chosen = chosen.and_then(|id| self.comments.get(id));
        match chosen.is_some_and(|comment| comment.lines().is_some()) {
            true => self.close_comments(false, window, cx),
            false => cx.propagate(),
        }
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn toggle_included(
        &mut self,
        _: &ToggleIncluded,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.comment_list.chosen {
            Some(id) => self.include(id, cx),
            None => cx.propagate(),
        }
    }

    /// Puts a comment in what's sent or copied, or takes it out.
    fn include(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.included = !comment.included;
        }
        cx.notify();
    }

    /// Takes every comment out, or when none is in, puts the unresolved ones back.
    fn include_all(&mut self, cx: &mut Context<Self>) {
        let included: Vec<_> = self.included().iter().map(|comment| comment.id).collect();
        let on = included.is_empty();
        let ids = match on {
            true => {
                let listed = self.listed().into_iter();
                let unresolved = listed.filter(|comment| !comment.thread.resolved);
                unresolved.map(|comment| comment.id).collect()
            }
            false => included,
        };
        for id in ids {
            if let Some(comment) = self.comments.get_mut(id) {
                comment.included = on;
            }
        }
        cx.notify();
    }

    /// The rows of the lines `comment` is on.
    fn comment_rows(&self, comment: &Comment) -> Option<std::ops::RangeInclusive<usize>> {
        let (file, (first, last)) = comment.file.zip(comment.lines())?;
        let row = |line| self.lines.row_of(file, line);
        Some(row(first)?..=row(last)?)
    }

    /// Shows the resolved comments under the rest, or hides them.
    pub(super) fn show_resolved(&mut self, cx: &mut Context<Self>) {
        let list = &mut self.comment_list;
        list.resolved_open = !list.resolved_open;
        let chosen = list.chosen.and_then(|id| self.comments.get(id));
        if chosen.is_some_and(|comment| comment.thread.resolved) {
            self.comment_list.chosen = None;
        }
        cx.notify();
    }
}
