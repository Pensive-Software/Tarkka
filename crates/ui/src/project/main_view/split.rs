//! Splits the main view in two halves, each with its own tabs and editor, moves tabs between them
//! and joins them again.

use std::mem;

use gpui::{AnyElement, Context, Subscription, Window, div, prelude::*};
use settings::Settings;

use super::{
    MainView,
    half::Half,
    halves::{Split, Which},
    panes::Edge,
};
use crate::project::tab_options::{TABS, TabsMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::project) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl MainView {
    /// A half's only tab stays, since the half it left would be empty.
    pub(in crate::project) fn split_tab(
        &mut self,
        at: usize,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.halves.split().is_some() || self.halves.used().tabs.len() < 2 {
            return;
        }
        let half = Half::new(&self.worktree, window, cx);
        self.halves.split_with(half, side);
        self.move_to_other_half(at, None, window, cx);
        self.show_mode(cx);
    }

    /// Goes to `to` in the other row, or else to its end. Moving a half's only tab gives the other
    /// half the whole main view.
    pub(in crate::project) fn move_to_other_half(
        &mut self,
        at: usize,
        to: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(other) = self.halves.which_other() else {
            return;
        };
        let used = self.halves.which_used();
        self.keep_place(used, cx);
        let tab = self.halves[used].tabs.close(at);
        self.show_selected(used, cx);
        self.halves.use_half(other);
        let tabs = &mut self.halves[other].tabs;
        let index = match (tabs.position(&tab.id()), to) {
            (Some(index), _) => index,
            (None, Some(to)) => tabs.insert(to, tab),
            (None, None) => tabs.push(tab),
        };
        self.pick_tab(index, window, cx);
        self.join_emptied_half();
    }

    pub(in crate::project) fn join_emptied_half(&mut self) {
        let empty = |which: Which| self.halves[which].tabs.len() == 0;
        let Some(other) = self.halves.which_other() else {
            return;
        };
        match (empty(self.halves.which_used()), empty(other)) {
            (false, false) => return,
            (true, false) => self.halves.use_half(other),
            (_, true) => {}
        }
        self.join_halves();
    }

    fn join_halves(&mut self) {
        self.joined |= self.halves.join();
    }

    /// Only one half shows without tabs.
    pub(in crate::project) fn join_when_tabs_off(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<Settings>(|this, cx| {
            let split = this.halves.split().is_some();
            if split && TABS.get_in(this.worktree.scope(), cx) == TabsMode::Off {
                this.join_halves();
                cx.notify();
            }
        })
    }

    pub(in crate::project) fn refocus_after_join(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.on_focus_lost(window, |this, window, cx| {
            if mem::take(&mut this.joined) {
                window.focus(&this.shown_focus(cx), cx);
            }
        })
    }

    /// The half that wasn't used last is quiet, and any click in it uses it.
    pub(super) fn render_halves(&self, split: &Split, cx: &mut Context<Self>) -> AnyElement {
        let used = self.halves.which_used();
        let halves = [Which::First, Which::Second].map(|which| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .when(which != used, |half| {
                    half.capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                        this.halves.use_half(which);
                        cx.notify();
                    }))
                })
                .child(self.render_half(which, cx))
                .into_any_element()
        });
        let names = ["first-half", "second-half", "split-edge"];
        split.edge.render(names, halves, Self::split_edge, cx)
    }

    fn split_edge(&mut self) -> Option<&mut Edge> {
        self.halves.split_mut().map(|split| &mut split.edge)
    }
}
