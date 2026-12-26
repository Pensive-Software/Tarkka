//! Splits the main view in two halves, each with its own tabs and editor, moves tabs between them
//! and joins them again.

use std::mem;

use gpui::{AnyElement, Context, Pixels, Subscription, Window, canvas, div, prelude::*, relative};
use settings::Settings;
use theme::{ActiveTheme, Dp, dp};

use super::{
    MainView,
    half::Half,
    halves::{Split, Which},
};
use crate::project::tab_options::{TABS, TabsMode};
use crate::{view_callback, view_callback_with};

/// The narrowest a half drags to beside the other.
const NARROWEST: Dp = dp(240.);
/// The shortest a half drags to above or below the other.
const SHORTEST: Dp = dp(160.);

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
        let half = Half::new(self.worktree.scope(), window, cx);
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
        let (down, share, bounds) = (split.down, split.share, split.bounds.clone());
        let used = self.halves.which_used();
        let fill = || div().flex().flex_1().min_w_0().min_h_0();
        let [first, second] = [Which::First, Which::Second].map(|which| {
            fill()
                .when(which != used, |half| {
                    half.capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                        this.halves.use_half(which);
                        cx.notify();
                    }))
                })
                .child(self.render_half(which, cx))
        });
        let edge = components::ResizeHandle::new("split-edge")
            .when(down, components::ResizeHandle::bottom)
            .on_resize(view_callback_with(cx, |this: &mut Self, by, window, cx| {
                this.drag_edge(by, window, cx)
            }))
            .on_reset(view_callback(cx, |this: &mut Self, _, cx| {
                if let Some(split) = this.halves.split_mut() {
                    split.share = 0.5;
                    cx.notify();
                }
            }));
        let first = div()
            .id("first-half")
            .debug_selector(|| "first-half".into())
            .relative()
            .flex()
            .flex_none()
            .min_w_0()
            .min_h_0()
            .border_color(cx.theme().colors.border_subtle)
            .map(|first| match down {
                true => first.w_full().h(relative(share)).border_b_1(),
                false => first.h_full().w(relative(share)).border_r_1(),
            })
            .child(first)
            .child(edge);
        let second = fill()
            .id("second-half")
            .debug_selector(|| "second-half".into())
            .child(second);
        let measure = canvas(move |drawn, _, _| bounds.set(drawn), |_, (), _, _| {})
            .absolute()
            .inset_0();
        let halves = fill()
            .relative()
            .when(down, |halves| halves.flex_col())
            .child(measure)
            .child(first)
            .child(second);
        halves.into_any_element()
    }

    /// Measures from where the edge was drawn, and keeps each half from getting too small.
    fn drag_edge(&mut self, by: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = self.halves.split_mut() else {
            return;
        };
        let bounds = split.bounds.get();
        let (size, least) = match split.down {
            true => (bounds.size.height, SHORTEST),
            false => (bounds.size.width, NARROWEST),
        };
        let least = least.to_pixels(window.rem_size());
        if size <= least * 2. {
            return;
        }
        let first = (size * split.share + by).max(least).min(size - least);
        split.share = first / size;
        cx.notify();
    }
}
