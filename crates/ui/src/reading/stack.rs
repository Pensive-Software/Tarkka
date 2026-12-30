//! A pull request's stack, listed over its files, and the keys that go to the next one in it.

use std::{cell::Cell, rc::Rc};

use components::{ListRow, SmoothScroll, draw_again};
use gpui::{Bounds, Context, Div, Pixels, Window, div, prelude::*, relative};
use model::{PullRequestState, PullRequestSummary, PullRequests};
use theme::{ActiveTheme, Typeset};

use super::{
    ReadingEvent, ReadingView, StackDown, StackUp, noted_bounds, pull_request::PullRequestPage,
};
use crate::{pull_request_icon::pull_request_icon, view_callback_with};

/// How much of the panel it takes at most. It scrolls when it's longer.
const TALLEST: f32 = 0.35;

#[derive(Default)]
pub(crate) struct Stack {
    /// From the one that merges first.
    pulls: Vec<PullRequestSummary>,
    /// Whether those that merged are among them, which the list of pull requests doesn't know.
    is_whole: bool,
    scroll: SmoothScroll,
    /// Where the list was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// What the list was like when the one on the page was brought into view.
    shown: Option<Shown>,
}

#[derive(Clone, Copy, PartialEq)]
struct Shown {
    row: usize,
    of: usize,
    room: Pixels,
}

impl Stack {
    /// What the list of pull requests knows of the stack `number` is in.
    pub fn listed(pulls: &PullRequests, number: usize) -> Self {
        let stack = pulls.stack(number).unwrap_or_default().iter();
        Self {
            pulls: stack
                .filter_map(|&number| pulls.get(number))
                .cloned()
                .collect(),
            ..Self::default()
        }
    }

    /// For another one in it, whose page scrolls the list by itself.
    pub fn for_another(&self) -> Self {
        Self {
            pulls: self.pulls.clone(),
            is_whole: self.is_whole,
            ..Self::default()
        }
    }

    pub(super) fn read(&mut self, whole: &[PullRequestSummary]) {
        self.pulls = whole.to_vec();
        self.is_whole = true;
    }

    /// Counted from the one that merges first. `None` when there's no other one.
    fn place(&self, number: usize) -> Option<usize> {
        let mut pulls = self.pulls.iter();
        let place = pulls.position(|pull| pull.number == number)?;
        (self.pulls.len() > 1).then_some(place)
    }
}

impl ReadingView {
    /// Lists `stack` until the forge has answered.
    pub fn in_stack(mut self, stack: Stack) -> Self {
        if let Some(pull_request) = &mut self.pull_request {
            pull_request.stack = stack;
        }
        self
    }

    pub fn stack(&self) -> Option<&Stack> {
        Some(&self.pull_request.as_ref()?.stack)
    }

    pub fn number(&self) -> Option<usize> {
        Some(self.overview()?.known.pull().number)
    }

    fn place_in_stack(&self) -> Option<(&Stack, usize)> {
        let stack = self.stack()?;
        Some((stack, stack.place(self.number()?)?))
    }

    pub(super) fn is_stacked(&self) -> bool {
        self.place_in_stack().is_some()
    }

    pub(super) fn stack_up(&mut self, _: &StackUp, _: &mut Window, cx: &mut Context<Self>) {
        self.go_in_stack(|place| place.checked_add(1), cx);
    }

    pub(super) fn stack_down(&mut self, _: &StackDown, _: &mut Window, cx: &mut Context<Self>) {
        self.go_in_stack(|place| place.checked_sub(1), cx);
    }

    fn go_in_stack(&self, next: fn(usize) -> Option<usize>, cx: &mut Context<Self>) {
        let next = self
            .place_in_stack()
            .and_then(|(stack, place)| stack.pulls.get(next(place)?));
        if let Some(next) = next {
            cx.emit(ReadingEvent::OpenStacked(next.clone().into()));
        }
    }

    /// `None` when it isn't stacked. The one that merges first is at the bottom.
    pub(super) fn stack_list(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (stack, place) = self.place_in_stack()?;
        let colors = &cx.theme().colors;
        let density = cx.density();
        let count = stack.pulls.len();
        let whole = (stack.is_whole).then(|| {
            let whole = format!("{}/{count}", place + 1);
            div()
                .debug_selector(|| format!("stack-place:{whole}"))
                .child(whole.clone())
        });
        let rows = stack.pulls.iter().enumerate().rev().map(|(at, pull)| {
            let word = match pull.state {
                PullRequestState::Merged => Some("merged"),
                PullRequestState::Closed => Some("closed"),
                PullRequestState::Open => pull.draft.then_some("draft"),
            };
            let word = word.map(|word| {
                let word = div()
                    .debug_selector(|| format!("{word}:{}", pull.number))
                    .child(word);
                word.typeset(density.small).text_color(colors.text_faint)
            });
            let to = pull.clone();
            ListRow::new(("stacked", pull.number), pull.title.clone())
                .narrow()
                .leading(pull_request_icon(pull, colors))
                .when_some(word, ListRow::trailing)
                .selected(at == place)
                .on_click(view_callback_with(
                    cx,
                    move |this: &mut Self, _: usize, window, cx| {
                        this.close_list(window, cx);
                        if this.number() != Some(to.number) {
                            cx.emit(ReadingEvent::OpenStacked(to.clone().into()));
                        }
                    },
                ))
        });
        let rows = (stack.scroll)
            .scrolls(div().id("stack"), cx)
            .flex()
            .flex_col()
            .min_h_0()
            .px_2()
            .children(rows);
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(density.row_height)
            .pl_4()
            .pr_4()
            .typeset(density.small)
            .text_color(colors.text_muted)
            .child("Stack")
            .children(whole);
        let list = div()
            .debug_selector(|| "stack".into())
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .max_h(relative(TALLEST))
            .pt_1()
            .pb_1p5()
            .border_b_1()
            .border_color(colors.border_subtle)
            .child(title)
            .child(rows)
            .child(noted_bounds(&stack.bounds));
        self.follow_in_stack(count - 1 - place, window);
        Some(list)
    }

    /// Keeps `row`, the one on the page, in view when the list changes or gets another size.
    fn follow_in_stack(&mut self, row: usize, window: &Window) {
        let Some(PullRequestPage { stack, .. }) = &mut self.pull_request else {
            return;
        };
        let rows = stack.scroll.handle();
        let of = stack.pulls.len();
        if rows.children_count() != of {
            // Only drawing the rows tells where they are.
            return draw_again(window);
        }
        let room = rows.bounds().size.height;
        let shown = Some(Shown { row, of, room });
        if stack.shown != shown {
            stack.scroll.show_child(row);
            stack.shown = shown;
        }
    }
}

#[cfg(test)]
mod tests;
