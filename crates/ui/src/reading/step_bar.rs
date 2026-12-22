//! The bar over the bottom of the page: its steps, how far along they are, and the list of keys
//! that opens over it.

use components::{KeyList, Step, StepBar};
use gpui::{Action, App, Context, Pixels, SharedString, Window, div, prelude::*};
use theme::{Density, Dp, dp};

use super::{Dismiss, FindFile, ReadingView, ShowKeys, StepBack, StepForward, steps::Next};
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
        let next = self.next_step(window, cx);
        let label: SharedString = match next {
            Next::More { lines: 1, .. } => "1 more line".into(),
            Next::More { lines, .. } => format!("{} more lines", grouped(lines)).into(),
            Next::Change(_) => "Next change".into(),
            Next::Unread(_) => "First unread file".into(),
            Next::Done => "Last change".into(),
        };
        let count = match self.lines.changes.len() {
            0 => "No changes".to_string(),
            changes => format!("{} of {}", grouped(self.current + 1), grouped(changes)),
        };
        let back = self.current > 0 || self.scroll_top() > Pixels::ZERO;
        let more = next != Next::Done;
        let keys = |action: &dyn Action| shortcut(action, cx);
        let bar = StepBar::new(
            "step-bar",
            Step::new("Back", keys(&StepBack)).enabled(back),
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
            .children(self.keys_open.then(|| key_list(cx)))
            .child(bar)
    }
}

/// Every key of the page, as the keymap has them.
fn key_list(cx: &App) -> KeyList {
    let rows: [(&str, &dyn Action); 5] = [
        ("Next change, or the rest of a long one", &StepForward),
        ("Back", &StepBack),
        ("Find a file", &FindFile),
        ("Close what's open", &Dismiss),
        ("This list", &ShowKeys),
    ];
    KeyList::new(rows.map(|(label, action)| {
        let keys = shortcut(action, cx);
        (label.into(), keys.into_iter().collect())
    }))
}
