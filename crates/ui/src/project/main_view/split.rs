//! The main view split in two halves, each with its own tabs and editor. The view's own half is
//! the one used last, and the split keeps the other one, so using the other half trades the two.

use std::{cell::Cell, mem, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, Pixels, Subscription, Window,
    canvas, div, prelude::*, relative,
};
use settings::Settings;
use theme::{ActiveTheme, Dp, dp};

use super::{
    half::Half,
    tabs::{Tab, TabId},
};
use crate::project::{
    ProjectView,
    tab_options::{TABS, TabsMode},
};
use crate::{editor::Editor, view_callback, view_callback_with};

/// The narrowest a half drags to beside the other.
const NARROWEST: Dp = dp(240.);
/// The shortest a half drags to above or below the other.
const SHORTEST: Dp = dp(160.);

/// Where a new half goes beside the one it's split from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::project) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

pub(in crate::project) struct Split {
    other: Half,
    /// Whether the halves are one above the other, rather than side by side.
    down: bool,
    /// Whether the other half is the left or top one.
    other_first: bool,
    /// How much of the main view the left or top half takes.
    share: f32,
    /// Where the halves were last drawn, to turn a drag of the edge into a share.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl ProjectView {
    /// Moves the tab at `at` into a new half on `side` of this one, and uses that half. A half's
    /// only tab stays, since the half it left would be empty.
    pub(in crate::project) fn split_tab(
        &mut self,
        at: usize,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.split.is_some() || self.half.tabs.len() < 2 {
            return;
        }
        // Moving the tab trades the halves, so the half this one becomes is the other way round.
        self.split = Some(Split {
            other: Half::new(self.worktree.scope(), window, cx),
            down: matches!(side, Side::Top | Side::Bottom),
            other_first: matches!(side, Side::Left | Side::Top),
            share: 0.5,
            bounds: Rc::default(),
        });
        self.move_to_other_half(at, None, window, cx);
        self.show_panel_editor_mode(cx);
    }

    /// Moves the tab at `at` to the other half, at `to` in its row or else at the row's end, and
    /// uses that half. Moving a half's only tab gives the other half the whole main view.
    pub(in crate::project) fn move_to_other_half(
        &mut self,
        at: usize,
        to: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.split.is_none() {
            return;
        }
        self.keep_place(cx);
        let tab = self.half.tabs.close(at);
        self.show_selected(cx);
        self.swap_halves();
        let id = tab.id();
        let index = match (self.half.tabs.position(&id), to) {
            (Some(index), _) => index,
            (None, Some(to)) => self.half.tabs.insert(to, tab),
            (None, None) => self.half.tabs.push(tab),
        };
        self.select_tab(index, cx);
        self.join_emptied_half();
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Makes the other half the one used last.
    fn use_other_half(&mut self, cx: &mut Context<Self>) {
        self.swap_halves();
        cx.notify();
    }

    /// Makes the half `editor` is in the one used last.
    pub(in crate::project) fn use_half_of(&mut self, editor: &Entity<Editor>) {
        if self
            .split
            .as_ref()
            .is_some_and(|split| split.other.editor == *editor)
        {
            self.swap_halves();
        }
    }

    /// Makes the half with the tab `id` the one used last.
    pub(in crate::project) fn use_half_with(&mut self, id: &TabId) {
        if self.in_other_half_only(id) {
            self.swap_halves();
        }
    }

    /// Runs `f` on the half with the tab `id`, or on the half used last if neither has it.
    pub(in crate::project) fn in_half_with<R>(
        &mut self,
        id: &TabId,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if self.in_other_half_only(id) {
            self.in_other_half(f).expect("the view is split")
        } else {
            f(self)
        }
    }

    /// Runs `f` on each half, the other one first.
    pub(in crate::project) fn in_each_half(&mut self, mut f: impl FnMut(&mut Self)) {
        self.in_other_half(&mut f);
        f(self);
    }

    fn in_other_half_only(&self, id: &TabId) -> bool {
        let in_other = |split: &Split| split.other.tabs.position(id).is_some();
        self.half.tabs.position(id).is_none() && self.split.as_ref().is_some_and(in_other)
    }

    /// Runs `f` on the other half, then goes back to the half used last, unless the view isn't
    /// split.
    fn in_other_half<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        self.split.as_ref()?;
        let used = self.half.editor.clone();
        self.swap_halves();
        let result = f(self);
        if self.half.editor != used {
            self.swap_halves();
        }
        Some(result)
    }

    /// Lets the other half take the whole main view once the half used last has no tabs, or
    /// keeps this one once the other has none.
    pub(in crate::project) fn join_emptied_half(&mut self) {
        let Some(split) = &self.split else {
            return;
        };
        let (used_empty, other_empty) = (self.half.tabs.len() == 0, split.other.tabs.len() == 0);
        if used_empty && !other_empty {
            self.swap_halves();
        }
        if used_empty || other_empty {
            self.join_halves();
        }
    }

    /// Moves the other half's tabs to the end of this half's row, and lets this half take the
    /// whole main view.
    fn join_halves(&mut self) {
        let Some(split) = self.split.take() else {
            return;
        };
        self.half.tabs.append(split.other.tabs);
        self.joined = true;
    }

    /// Joins the halves once tabs are turned off, since only one half shows without them.
    pub(in crate::project) fn join_when_tabs_off(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<Settings>(|this, cx| {
            if this.split.is_some() && TABS.get_in(this.worktree.scope(), cx) == TabsMode::Off {
                this.join_halves();
                cx.notify();
            }
        })
    }

    /// Gives the focus to what the main view shows once the half that held it was joined away.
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

    /// What takes the keyboard for the tab this half shows: the editor for a file, or else what
    /// the tab's item offers, or the view.
    fn shown_focus(&self, cx: &App) -> FocusHandle {
        match self.half.tabs.selected() {
            Some(Tab::File(_)) => self.half.editor.focus_handle(cx),
            Some(Tab::Item(item)) => item.focus(cx).unwrap_or(self.focus_handle.clone()),
            None => self.focus_handle.clone(),
        }
    }

    fn swap_halves(&mut self) {
        let Some(split) = &mut self.split else {
            return;
        };
        mem::swap(&mut self.half, &mut split.other);
        split.other_first = !split.other_first;
    }

    /// The tabs of the half used last, then those of the other half.
    pub(in crate::project) fn tabs_of_both_halves(&self) -> impl Iterator<Item = &Tab> {
        let other = self.split.iter().flat_map(|split| split.other.tabs.iter());
        self.half.tabs.iter().chain(other)
    }

    /// Whether the view is split, as a tab's menu asks.
    pub(in crate::project) fn is_split(&self) -> bool {
        self.split.is_some()
    }

    /// The two halves with the edge between them, the other one quiet and used on any click in
    /// it. `half` draws the half used last.
    pub(in crate::project) fn render_halves(
        &mut self,
        half: impl Fn(&Self, bool, &mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let split = self.split.as_ref()?;
        let (down, share, bounds) = (split.down, split.share, split.bounds.clone());
        let used = half(self, false, cx);
        let other = self.in_other_half(|this| half(this, true, cx))?;
        let fill = || div().flex().flex_1().min_w_0().min_h_0();
        let other = fill()
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.use_other_half(cx)))
            .child(other);
        let used = fill().child(used);
        let other_first = self.split.as_ref()?.other_first;
        let (first, second) = match other_first {
            true => (other.into_any_element(), used.into_any_element()),
            false => (used.into_any_element(), other.into_any_element()),
        };
        let edge = components::ResizeHandle::new("split-edge")
            .when(down, components::ResizeHandle::bottom)
            .on_resize(view_callback_with(cx, |this: &mut Self, by, window, cx| {
                this.drag_edge(by, window, cx)
            }))
            .on_reset(view_callback(cx, |this: &mut Self, _, cx| {
                if let Some(split) = &mut this.split {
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
        Some(halves.into_any_element())
    }

    /// Moves the edge to `by` past where it was drawn, keeping each half from getting too small.
    fn drag_edge(&mut self, by: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = &mut self.split else {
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
