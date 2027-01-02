//! Moves through the page: steps, jumps and the wheel, and which change is the one being read.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{App, Context, Pixels, ScrollEvent, Window};
use theme::{Dp, dp};

use super::{
    ReadingEvent, ReadingView, StepBack, StepForward,
    comments::Status,
    line_menu::LineMenu,
    loading::Loading,
    steps::{Back, Next},
};
use crate::popover::PopoverHost;

/// How long a step or a click takes to glide there.
pub(super) const GLIDE: Duration = Duration::from_millis(200);
/// How far below the top of the page the file being read is looked for while it scrolls.
const TRACKING_LINE: Dp = dp(60.);

/// A file to go to once it's on the page and laid out.
pub(super) struct Wanted {
    path: PathBuf,
    /// Set when no files showed yet as it was asked for, so the page opens there.
    opens: bool,
}

impl ReadingView {
    /// From far away the glide starts two screens off, so it still shows which way it went.
    pub(super) fn glide(&mut self, scroll: Pixels, window: &Window, cx: &mut Context<Self>) {
        self.pinned = true;
        self.close_blame_card(cx);
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        if cx.reduce_motion() {
            self.scroll.jump_to(-scroll);
            return;
        }
        let far = bounds.size.height * 2.;
        let away = scroll - self.scroll_top();
        if away > far {
            self.scroll.jump_to(far - scroll);
        } else if away < -far {
            self.scroll.jump_to(-far - scroll);
        }
        self.scroll.glide_to(-scroll, GLIDE, window, cx);
    }

    pub(super) fn go_to_change(&mut self, change: usize, window: &Window, cx: &mut Context<Self>) {
        if !self.is_measured(window, cx) {
            return;
        }
        let landing = self.steps(window, cx).landing(change);
        self.set_current(change, cx);
        self.pick_change(change);
        self.glide(landing, window, cx);
        cx.notify();
    }

    /// Waits for the file while it's still being read.
    pub fn go_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let opens = !matches!(self.loading, Loading::Done { .. });
        self.wanted = Some(Wanted { path, opens });
        cx.notify();
    }

    /// The path of the file it was asked to go to and hasn't yet, or else of the one being read.
    pub fn heading_for(&self) -> Option<&Path> {
        let wanted = self.wanted.as_ref().map(|wanted| &*wanted.path);
        wanted.or_else(|| self.reading())
    }

    /// True until the page has opened on the file it was asked for.
    pub(super) fn opens_elsewhere(&self) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| wanted.opens)
    }

    /// Call it once the page can scroll to the file.
    pub(super) fn go_to_wanted(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        let Some(file) = self.file_at(&wanted.path) else {
            let opens = false;
            self.wanted = (self.incoming.is_some()).then_some(Wanted { opens, ..wanted });
            return;
        };
        let change = self.lines.changes_in(file).start;
        self.go_to_change(change, window, cx);
        if wanted.opens {
            self.scroll.jump_to(self.scroll.headed());
        }
    }

    pub(super) fn go_to_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.lines.changes_in(file);
        if !changes.is_empty() {
            self.go_to_change(changes.start, window, cx);
        }
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn set_current(&mut self, change: usize, cx: &mut Context<Self>) {
        self.read_at(change, false, cx);
    }

    /// The first change is the one a step goes to from there.
    pub(super) fn read_overview(&mut self, cx: &mut Context<Self>) {
        self.read_at(0, true, cx);
    }

    fn read_at(&mut self, change: usize, on_overview: bool, cx: &mut Context<Self>) {
        let from = self.current_file();
        self.current = change;
        if let Some(overview) = self.overview_mut() {
            overview.being_read = on_overview;
        }
        let to = self.current_file();
        if from != to {
            self.list.slide(from, to, cx);
            cx.emit(ReadingEvent::Moved);
        }
    }

    pub(super) fn next_step(&self, window: &Window, cx: &App) -> Next {
        let Some(band) = self.band_ahead(window, cx) else {
            return Next::Change(1);
        };
        if self.reads_overview() {
            return match self.lines.changes.is_empty() {
                true => Next::Done,
                false => Next::Change(0),
            };
        }
        self.steps(window, cx).next(self.current, band)
    }

    pub(super) fn step_forward(
        &mut self,
        _: &StepForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.comment_list.is_open() {
            return self.step_comment(1, window, cx);
        }
        if !self.is_measured(window, cx) {
            return;
        }
        match self.next_step(window, cx) {
            Next::More { scroll, .. } => self.glide(scroll, window, cx),
            Next::Change(change) => self.go_to_change(change, window, cx),
            Next::Done if self.comments.unsent().next().is_none() => {}
            Next::Done => {
                self.close_list_over_page(window, cx);
                self.open_comments(Status::Unsent, cx)
            }
        }
        cx.notify();
    }

    pub(super) fn step_back(&mut self, _: &StepBack, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            return self.step_comment(-1, window, cx);
        }
        self.measure(window, cx);
        let Some(band) = self.band_ahead(window, cx) else {
            return;
        };
        match self.steps(window, cx).back(self.current, band) {
            Back::More(scroll) => self.glide(scroll, window, cx),
            Back::Change(change) => self.go_to_change(change, window, cx),
            Back::Start => {
                self.read_overview(cx);
                self.glide(Pixels::ZERO, window, cx);
            }
        }
        cx.notify();
    }

    /// Makes a change current as the page scrolls: the last one at or above where a step lands one,
    /// or the file's first when none has got that far. The file is the last whose header has passed
    /// `TRACKING_LINE`, and over the first it's the overview that's read. Does nothing while the
    /// current change is one that was stepped to.
    pub(super) fn track(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.pinned || self.geometry.rows() == 0 {
            return;
        }
        let rem = window.rem_size();
        let line = self.scroll_top() + TRACKING_LINE.to_pixels(rem);
        if self.is_pull_request() && line < self.geometry.top(0) {
            return self.read_overview(cx);
        }
        let file = self.lines.rows[self.geometry.row_at(line)].file;
        let changes = self.lines.changes_in(file);
        if changes.is_empty() {
            return;
        }
        let steps = self.steps(window, cx);
        let landed = self.scroll_top() + steps.lengths.landing + steps.lengths.line / 2.;
        let reached = self.lines.changes[changes.clone()]
            .partition_point(|change| self.geometry.top(change.rows.start) <= landed);
        self.set_current(changes.start + reached.saturating_sub(1), cx);
    }

    pub(super) fn wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pinned = false;
        self.close_blame_card(cx);
        PopoverHost::<LineMenu>::close_popover(self, window, cx);
        let view = cx.entity_id();
        self.scroll.wheel(event, view, window, cx);
    }
}
