//! The bar over the bottom of the page: its steps, how far along they are, and the list of keys
//! that opens over it.

use components::{KeyList, Step, StepBar};
use gpui::{Action, App, Context, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Density, Dp, dp};

use super::{
    Dismiss, FindFile, GoToEnd, GoToLines, GoToTop, OpenMerge, PageDown, PageUp, PickDown,
    PickMoreDown, PickMoreUp, PickUp, ReadingView, ShowKeys, StackDown, StackUp, StageFile,
    StepBack, StepForward, ToggleIncluded, ToggleResolved, UndoDrop, WriteComment, WriteReply,
    WriteReview, comments::Comment, noted_bounds, steps::Next,
};
use crate::{grouped::grouped, shortcut::shortcut, text_editing::Copy, view_callback};

const BAR_MARGIN: Dp = dp(12.);

/// How much of the bottom of the page it covers.
pub(super) fn room(density: &Density) -> Dp {
    StepBar::height(density) + BAR_MARGIN
}

/// The one `at`, counted from zero, among `all` of them, and the same in little room.
pub(super) fn count_of(at: usize, all: usize) -> [String; 2] {
    let (at, all) = (grouped(at + 1), grouped(all));
    [format!("{at} of {all}"), format!("{at}/{all}")]
}

/// What the bar says, with a short way to say it where there's little room.
pub(super) struct Along {
    /// What the next step does.
    pub label: SharedString,
    pub short: &'static str,
    pub count: [String; 2],
    pub back: bool,
    pub more: bool,
}

impl ReadingView {
    fn change_steps(&self, window: &Window, cx: &App) -> Along {
        let next = self.next_step(window, cx);
        let unsent = self.comments.unsent().next().is_some();
        let (label, short): (SharedString, _) = match next {
            Next::More { lines: 1, .. } => ("1 more line".into(), "More"),
            Next::More { lines, .. } => (format!("{} more lines", grouped(lines)).into(), "More"),
            Next::Change(_) if self.reads_overview() => ("First change".into(), "First"),
            Next::Change(_) => ("Next change".into(), "Next"),
            Next::Done if unsent => ("Your comments".into(), "Comments"),
            Next::Done => ("Last change".into(), "Last"),
        };
        Along {
            label,
            short,
            count: match self.lines.changes.len() {
                0 => ["No changes".into(), "0".into()],
                1 if self.reads_overview() => ["1 change".into(), "1".into()],
                changes if self.reads_overview() => {
                    [format!("{} changes", grouped(changes)), grouped(changes)]
                }
                changes => count_of(self.current, changes),
            },
            back: self.current > 0 || self.scroll_top() > Pixels::ZERO,
            more: next != Next::Done || unsent,
        }
    }

    pub(super) fn step_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let along = self.comment_steps();
        let along = along.unwrap_or_else(|| self.change_steps(window, cx));
        let keys = |action: &dyn Action| shortcut(action, cx);
        let rem = window.rem_size();
        let page = self.bounds.get().map(|bounds| bounds.size);
        let [count, short_count] = along.count;
        let bar = StepBar::new(
            "step-bar",
            Step::new("Back", keys(&StepBack)).enabled(along.back),
            Step::new(along.label, keys(&StepForward).filter(|_| along.more))
                .short(along.short)
                .enabled(along.more),
            count,
        )
        .short_count(short_count)
        .room(page.map(|page| page.width - (BAR_MARGIN * 2.).to_pixels(rem)))
        .help_open(self.keys_open)
        .on_back(view_callback(cx, |this: &mut Self, window, cx| {
            this.step_back(&StepBack, window, cx)
        }))
        .on_next(view_callback(cx, |this: &mut Self, window, cx| {
            this.step_forward(&StepForward, window, cx)
        }))
        .on_help(view_callback(cx, |this: &mut Self, window, cx| {
            this.show_keys(&ShowKeys, window, cx)
        }));
        let over = room(cx.density()) + BAR_MARGIN * 2.;
        let tallest = page.map(|page| page.height - over.to_pixels(rem));
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(BAR_MARGIN)
            .px(BAR_MARGIN)
            .flex()
            .justify_center()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .max_w_full()
                    .child(noted_bounds(&self.comment_list.steps))
                    .children(self.keys_open.then(|| self.key_list(cx).tallest(tallest)))
                    .child(bar),
            )
    }
}

impl ReadingView {
    /// Every key of the page, or of the list of comments while it's over it.
    fn key_list(&self, cx: &App) -> KeyList {
        let finds = !self.listed_beside;
        let stages = self.subject.is_uncommitted();
        let reviews = self.is_pull_request();
        let replies = self.comments.threads().any(Comment::can_reply);
        let merges = self.offers_merge(cx);
        let stacked = self.is_stacked();
        let resolves = self.comments.threads().any(Comment::can_resolve);
        // Whether each one does something here, what it does and the actions it runs.
        let rows: &[(bool, &'static str, &[&dyn Action])] = match self.comment_list.is_open() {
            true => &[
                (true, "Next comment", &[&StepForward]),
                (true, "Back", &[&StepBack]),
                (true, "Scroll by a page", &[&PageUp, &PageDown]),
                (true, "Go to the top or the end", &[&GoToTop, &GoToEnd]),
                (true, "Tick it or clear it", &[&ToggleIncluded]),
                (replies, "Reply to it", &[&WriteReply]),
                (resolves, "Resolve it, or reopen it", &[&ToggleResolved]),
                (true, "Go to its lines", &[&GoToLines]),
                (true, "Undo deleting one", &[&UndoDrop]),
                (true, "Close the comments", &[&Dismiss]),
            ],
            false => &[
                (
                    true,
                    "Next change, or the rest of a long one",
                    &[&StepForward],
                ),
                (true, "Back", &[&StepBack]),
                (true, "Scroll by a page", &[&PageUp, &PageDown]),
                (true, "Go to the top or the end", &[&GoToTop, &GoToEnd]),
                (stages, "Stage the file, or unstage it", &[&StageFile]),
                (true, "Pick a line", &[&PickUp, &PickDown]),
                (true, "Pick several lines", &[&PickMoreUp, &PickMoreDown]),
                (true, "Comment on them", &[&WriteComment]),
                (true, "Copy them", &[&Copy]),
                (reviews, "Submit your review", &[&WriteReview]),
                (merges, "Merge it", &[&OpenMerge]),
                (stacked, "Go up its stack, or down", &[&StackUp, &StackDown]),
                (true, "Undo discarding a comment", &[&UndoDrop]),
                (finds, "Find a file", &[&FindFile]),
                (true, "Close what's open", &[&Dismiss]),
                (true, "This list", &[&ShowKeys]),
            ],
        };
        let rows = rows.iter().filter(|(shows, ..)| *shows);
        KeyList::new(rows.map(|(_, label, actions)| {
            let keys = actions.iter().filter_map(|action| shortcut(*action, cx));
            ((*label).into(), keys.collect())
        }))
    }
}
