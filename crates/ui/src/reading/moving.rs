//! Moves through the page: steps, jumps and the wheel, which change is the one being read, and
//! what counts as read on the way.

use std::{path::PathBuf, time::Duration};

use gpui::{App, Context, Pixels, ScrollEvent, Window};
use theme::{Dp, dp};

use super::{
    ReadingEvent, ReadingView, StepBack, StepForward,
    loading::Loading,
    steps::{Back, Next},
};

/// How long a step or a click takes to glide there.
const GLIDE: Duration = Duration::from_millis(200);
/// How far below the top of the page the file being read is looked for while it scrolls.
const TRACKING_LINE: Dp = dp(60.);
/// How long a line is on screen before it counts as read.
const READ_AFTER: Duration = Duration::from_secs(1);

/// A file to go to once it's on the page and laid out.
pub(super) struct Wanted {
    path: PathBuf,
    /// Whether no files showed yet when it was asked for, so the page opens there.
    opens: bool,
}

impl ReadingView {
    fn mark_read(&mut self, window: &Window, cx: &App) {
        let Some(band) = self.band(window, cx) else {
            return;
        };
        let slack = dp(2.).to_pixels(window.rem_size());
        // A step shows a row under a line already read, so one that doesn't fit there is never
        // on screen whole. It's read once its end is.
        let tall = band.height() - self.steps(window, cx).lengths.line;
        for row in self.geometry.row_at(band.top)..self.geometry.rows() {
            if self.geometry.bottom(row) > band.bottom + slack {
                break;
            }
            let shown = &self.lines.rows[row];
            let top = self.geometry.top(row);
            if let Some(line) = shown.changed
                && (top >= band.top - slack || self.geometry.bottom(row) - top > tall)
            {
                self.files[shown.file].progress.read(line);
            }
        }
    }

    /// Glides to `scroll`. From far away it starts two screens off, so the glide still shows which
    /// way it went.
    pub(super) fn glide(&mut self, scroll: Pixels, window: &Window, cx: &mut Context<Self>) {
        self.pinned = true;
        let Some(bounds) = self.bounds.get() else {
            self.pending = Some(scroll);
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

    /// Goes to the file at `path`, once it's there if it's still being read.
    pub fn go_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let opens = !matches!(self.loading, Loading::Done { .. });
        self.wanted = Some(Wanted { path, opens });
        cx.notify();
    }

    /// Whether the page is about to open somewhere other than its top.
    pub(super) fn opens_elsewhere(&self) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| wanted.opens)
    }

    /// Goes to the file asked for, now that the page can scroll to it.
    pub(super) fn go_to_wanted(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        let mut files = self.files.iter();
        let file = files.position(|file| file.file.change.path == wanted.path);
        let Some(file) = file else {
            let opens = false;
            self.wanted = (self.incoming.is_some()).then_some(Wanted { opens, ..wanted });
            return;
        };
        if !wanted.opens {
            self.mark_read(window, cx);
        }
        let change = self.lines.changes_in(file).start;
        self.go_to_change(change, window, cx);
        if wanted.opens {
            self.scroll.jump_to(self.scroll.headed());
        }
    }

    pub(super) fn go_to_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.mark_read(window, cx);
        let changes = self.lines.changes_in(file);
        if !changes.is_empty() {
            self.go_to_change(changes.start, window, cx);
        }
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn set_current(&mut self, change: usize, cx: &mut Context<Self>) {
        let from = self.current_file();
        self.current = change;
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
        self.steps(window, cx).next(self.current, band, || {
            let here = self.current_file();
            (0..self.files.len()).find(|&file| file != here && !self.files[file].progress.is_done())
        })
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
        let next = self.next_step(window, cx);
        self.mark_read(window, cx);
        match next {
            Next::More { scroll, .. } => self.glide(scroll, window, cx),
            Next::Change(change) => self.go_to_change(change, window, cx),
            Next::Unread(file) => {
                let change = self.lines.changes_in(file).start;
                self.go_to_change(change, window, cx);
            }
            Next::Done if self.comments.unsent().next().is_none() => {}
            Next::Done => self.open_comments(false, cx),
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
            Back::Start => self.glide(Pixels::ZERO, window, cx),
        }
        cx.notify();
    }

    /// Makes the change under the top of the page current, unless it was stepped to: the last
    /// one there of the last file whose header has passed `TRACKING_LINE`.
    pub(super) fn track(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.pinned || self.geometry.rows() == 0 {
            return;
        }
        let rem = window.rem_size();
        let line = self.scroll_top() + TRACKING_LINE.to_pixels(rem);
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

    /// Starts the wait before what's on screen counts as read, when the page has moved.
    pub(super) fn settle(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.comment_list.is_open() {
            return;
        }
        let scrolled = self.scroll_top();
        if self.reading.is_some() && scrolled == self.scrolled {
            return;
        }
        self.scrolled = scrolled;
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(READ_AFTER).await;
            this.update_in(cx, |this, window, cx| {
                this.mark_read(window, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pinned = false;
        let view = cx.entity_id();
        self.scroll.wheel(event, view, window, cx);
    }
}
