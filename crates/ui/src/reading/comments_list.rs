//! The list of comments: which it shows, stepping through them and ticking them.

mod open_comment;
mod panel;
mod rows;
mod sending;

use std::{cell::Cell, rc::Rc};

use gpui::{Bounds, Context, Pixels, Task, Window};

use super::{
    GoToLines, ReadingView, ToggleIncluded,
    comments::{Comment, CommentId, Status},
    picking::{Pick, PickedBy},
    step_bar::{Along, count_of},
};
use components::SmoothScroll;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Copying {
    Included,
    Open(CommentId),
}

/// Where the page was before the list opened, to go back to.
pub(super) struct Home {
    pub current: usize,
    /// How far down the page was, if the overview was being read.
    on_overview: Option<Pixels>,
    pub pick: Option<Pick>,
    picked_by: PickedBy,
    /// The row at the top, and how far past it the page was.
    pub top: Option<(usize, Pixels)>,
}

/// Which part of the open comment to scroll to. That waits until the comment has been drawn, since
/// its height isn't known before.
#[derive(Clone, Copy, Default, PartialEq)]
enum Reveal {
    #[default]
    Nothing,
    Start,
    /// The end, where something is being added. The comment has been drawn with the addition once
    /// its height differs from `height_before`.
    End {
        height_before: Option<Pixels>,
    },
}

#[derive(Default)]
pub(super) struct CommentsList {
    pub home: Option<Home>,
    lists: Status,
    chosen: Option<CommentId>,
    resolved_open: bool,
    prompt_open: bool,
    scroll: Option<SmoothScroll>,
    prompt_scroll: Option<SmoothScroll>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the button that opens it is, and the step bar.
    pub button: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub steps: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The open comment and how tall it was drawn. Every other row's height is known.
    open_height: Rc<Cell<Option<(CommentId, Pixels)>>>,
    reveal: Reveal,
    copied: Option<(Copying, Task<()>)>,
}

impl CommentsList {
    pub fn is_open(&self) -> bool {
        self.home.is_some()
    }

    pub fn chosen(&self) -> Option<CommentId> {
        self.chosen
    }

    /// Scrolls to the end of the open comment. Call it just before something is added there, such as
    /// a reply box.
    pub fn reveal_end(&mut self) {
        let drawn = self.open_height.get();
        let drawn = drawn.filter(|(id, _)| self.chosen == Some(*id));
        self.reveal = Reveal::End {
            height_before: drawn.map(|(_, height)| height),
        };
    }

    /// Scrolls the comments, or the prompt made of them while that shows.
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
    /// Only a pull request has comments on the forge.
    fn lists_sent(&self) -> bool {
        self.comment_list.lists == Status::OnForge && self.is_pull_request()
    }

    pub(super) fn chosen_comment(&self) -> Option<&Comment> {
        self.comments.get(self.comment_list.chosen()?)
    }

    /// Puts the resolved ones last, when they show.
    fn listed(&self) -> Vec<&Comment> {
        if !self.lists_sent() {
            return self.comments.unsent().collect();
        }
        let resolved = self
            .comments
            .folded_away()
            .filter(|_| self.comment_list.resolved_open);
        self.comments.threads().chain(resolved).collect()
    }

    fn listed_ids(&self) -> Vec<CommentId> {
        self.listed().iter().map(|comment| comment.id).collect()
    }

    /// Includes resolved ones too once they're ticked, even while they don't show.
    fn included(&self) -> Vec<&Comment> {
        if !self.lists_sent() {
            let unsent = self.comments.unsent();
            return unsent.filter(|comment| comment.included).collect();
        }
        let sent = self.comments.threads().chain(self.comments.folded_away());
        sent.filter(|comment| comment.included).collect()
    }

    /// Counts the comments waiting to be sent or resolved.
    pub(super) fn waiting(&self) -> usize {
        self.comments.unsent().count() + self.comments.unresolved().count()
    }

    pub(super) fn toggle_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            self.close_comments(true, window, cx);
        } else {
            let status = match self.comments.unsent().next() {
                Some(_) => Status::Unsent,
                None => Status::OnForge,
            };
            self.open_comments(status, cx);
        }
        window.focus(&self.focus_handle, cx);
    }

    /// Lists the comments with `status`.
    pub(super) fn open_comments(&mut self, status: Status, cx: &mut Context<Self>) {
        self.keys_open = false;
        self.close_forms(cx);
        let top = self.top();
        let on_overview = self.reads_overview().then(|| self.scroll_top());
        let list = &mut self.comment_list;
        list.lists = status;
        list.chosen = None;
        if list.home.is_none() {
            list.home = Some(Home {
                current: self.current,
                on_overview,
                pick: self.pick,
                picked_by: self.picked_by,
                top,
            });
        }
        cx.notify();
    }

    /// `back` goes to where the page was before the list opened.
    pub(super) fn close_comments(&mut self, back: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(home) = self.comment_list.home.take() else {
            return;
        };
        let moved = self.comment_list.chosen.take().is_some();
        if back && moved {
            self.pick = home.pick;
            self.picked_by = home.picked_by;
            if let Some(scroll) = home.on_overview {
                self.read_overview(cx);
                self.glide(scroll, window, cx);
                return cx.notify();
            }
            self.set_current(home.current, cx);
            if let Some((row, past)) = home.top {
                self.measure(window, cx);
                self.glide(self.geometry.top(row) + past, window, cx);
            }
        }
        cx.notify();
    }

    /// Going back past the first comment closes the one open, and once none is, the list.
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

    /// The step bar says this while the list is open.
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

    /// Brings the comment's lines into view beside the list, or its file.
    pub(super) fn choose_comment(
        &mut self,
        id: Option<CommentId>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.comment_list;
        list.chosen = id;
        list.prompt_open = false;
        list.reveal = match id {
            Some(_) => Reveal::Start,
            None => Reveal::Nothing,
        };
        if let Some(id) = id {
            self.go_to_comment(id, window, cx);
        }
        cx.notify();
    }

    /// Brings its lines into view, or its file for one on all of it.
    pub(super) fn go_to_comment(&mut self, id: CommentId, window: &Window, cx: &mut Context<Self>) {
        let comment = self.comments.get(id);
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
        let on_file = self.comments.get(id);
        let file = on_file.filter(|comment| comment.is_on_file());
        if let Some(file) = file.and_then(|comment| comment.file)
            && self.is_measured(window, cx)
        {
            self.pick = None;
            self.set_current(self.lines.changes_in(file).start, cx);
            let top = self.geometry.top(self.lines.header(file));
            self.glide(top, window, cx);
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

    fn include(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(comment) = self.comments.get_mut(id) {
            comment.included = !comment.included;
        }
        self.mark_pending(cx);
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
        self.mark_pending(cx);
        cx.notify();
    }

    fn comment_rows(&self, comment: &Comment) -> Option<std::ops::RangeInclusive<usize>> {
        let (file, (first, last)) = comment.file.zip(comment.lines())?;
        let row = |line| self.lines.row_of(file, line);
        Some(row(first)?..=row(last)?)
    }

    /// Shows them under the rest.
    pub(super) fn show_resolved(&mut self, cx: &mut Context<Self>) {
        let list = &mut self.comment_list;
        list.resolved_open = !list.resolved_open;
        let chosen = list.chosen.and_then(|id| self.comments.get(id));
        if chosen.is_some_and(Comment::is_folded_away) {
            self.comment_list.chosen = None;
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
