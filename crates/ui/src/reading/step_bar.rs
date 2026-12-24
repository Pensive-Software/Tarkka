//! The bar over the bottom of the page: its steps, how far along they are, and the list of keys
//! that opens over it.

use components::{KeyList, Step, StepBar};
use gpui::{Action, App, Context, Pixels, SharedString, Window, div, prelude::*};
use theme::{Density, Dp, dp};

use super::{
    Dismiss, FindFile, GoToEnd, GoToLines, GoToTop, PageDown, PageUp, PickDown, PickMoreDown,
    PickMoreUp, PickUp, ReadingView, ShowKeys, StageFile, StepBack, StepForward, ToggleIncluded,
    UndoDrop, WriteComment, steps::Next,
};
use crate::{shortcut::shortcut, view_callback};

/// Between the step bar and the bottom of the page.
const BAR_MARGIN: Dp = dp(12.);

/// How much of the bottom of the page it covers.
pub(super) fn room(density: &Density) -> Dp {
    StepBar::height(density) + BAR_MARGIN
}

/// `count` as people write it, with a comma between thousands.
fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

impl ReadingView {
    pub(super) fn step_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (label, count, back, more) = match self.comment_steps() {
            Some(steps) => steps,
            None => {
                let next = self.next_step(window, cx);
                let unsent = self.comments.unsent().next().is_some();
                let label: SharedString = match next {
                    Next::More { lines: 1, .. } => "1 more line".into(),
                    Next::More { lines, .. } => format!("{} more lines", grouped(lines)).into(),
                    Next::Change(_) => "Next change".into(),
                    Next::Done if unsent => "Your comments".into(),
                    Next::Done => "Last change".into(),
                };
                let count = match self.lines.changes.len() {
                    0 => "No changes".to_string(),
                    changes => format!("{} of {}", grouped(self.current + 1), grouped(changes)),
                };
                let back = self.current > 0 || self.scroll_top() > Pixels::ZERO;
                (label, count, back, next != Next::Done || unsent)
            }
        };
        let keys = |action: &dyn Action| shortcut(action, cx);
        let narrow = self.is_narrow(window);
        let bar = StepBar::new(
            "step-bar",
            Step::new("Back", keys(&StepBack).filter(|_| !narrow)).enabled(back),
            Step::new(label, keys(&StepForward).filter(|_| more)).enabled(more),
            count,
        )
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
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(BAR_MARGIN)
            .px(BAR_MARGIN)
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .children(self.keys_open.then(|| self.key_list(cx)))
            .child(bar)
    }
}

impl ReadingView {
    /// Every key of the page, or of the list of comments while it's over it, as the keymap has them.
    fn key_list(&self, cx: &App) -> KeyList {
        let finds = !self.listed_beside;
        let stages = self.subject.is_uncommitted();
        // Whether each one does something here, what it does and the actions it runs.
        let rows: &[(bool, &'static str, &[&dyn Action])] = match self.comment_list.is_open() {
            true => &[
                (true, "Next comment", &[&StepForward]),
                (true, "Back", &[&StepBack]),
                (true, "Scroll by a page", &[&PageUp, &PageDown]),
                (true, "Go to the top or the end", &[&GoToTop, &GoToEnd]),
                (true, "Tick it or clear it", &[&ToggleIncluded]),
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
