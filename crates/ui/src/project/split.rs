//! The main view split in two halves, each with its own tabs and editor. The view's own half is
//! the one used last, and the split keeps the other one, so using the other half trades the two.

use std::{cell::Cell, mem, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle, Focusable, Pixels,
    Subscription, Window, canvas, div, prelude::*, relative,
};
use settings::Settings;
use theme::{ActiveTheme, Dp, dp};

use super::{
    ProjectView,
    half::Half,
    tab_options::{TABS, TabsMode},
    tabs::{Tab, TabId},
};
use crate::{editor::Editor, view_callback, view_callback_with};

/// The narrowest a half drags to beside the other.
const NARROWEST: Dp = dp(240.);
/// The shortest a half drags to above or below the other.
const SHORTEST: Dp = dp(160.);

/// Where a new half goes beside the one it's split from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

pub(super) struct Split {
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
    pub(super) fn split_tab(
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
            other: Half::new(self.scope(), window, cx),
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
    pub(super) fn move_to_other_half(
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
    pub(super) fn use_half_of(&mut self, editor: &Entity<Editor>) {
        if self
            .split
            .as_ref()
            .is_some_and(|split| split.other.editor == *editor)
        {
            self.swap_halves();
        }
    }

    /// Makes the half whose tab row is `bar` the one used last. False when neither half's is.
    pub(super) fn use_half_of_bar(&mut self, bar: &ElementId) -> bool {
        if Self::tab_bar_id(&self.half.editor) == *bar {
            return true;
        }
        let other = (self.split.as_ref())
            .is_some_and(|split| Self::tab_bar_id(&split.other.editor) == *bar);
        if other {
            self.swap_halves();
        }
        other
    }

    /// Makes the half with the tab `id` the one used last.
    pub(super) fn use_half_with(&mut self, id: &TabId) {
        if self.in_other_half_only(id) {
            self.swap_halves();
        }
    }

    /// Runs `f` on the half with the tab `id`, or on the half used last if neither has it.
    pub(super) fn in_half_with<R>(&mut self, id: &TabId, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.in_other_half_only(id) {
            self.in_other_half(f).expect("the view is split")
        } else {
            f(self)
        }
    }

    /// Runs `f` on each half, the other one first.
    pub(super) fn in_each_half(&mut self, mut f: impl FnMut(&mut Self)) {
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
    pub(super) fn join_emptied_half(&mut self) {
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
    pub(super) fn join_when_tabs_off(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<Settings>(|this, cx| {
            if this.split.is_some() && TABS.get_in(this.scope(), cx) == TabsMode::Off {
                this.join_halves();
                cx.notify();
            }
        })
    }

    /// Gives the focus to what the main view shows once the half that held it was joined away.
    pub(super) fn refocus_after_join(window: &mut Window, cx: &mut Context<Self>) -> Subscription {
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
    pub(super) fn tabs_of_both_halves(&self) -> impl Iterator<Item = &Tab> {
        let other = self.split.iter().flat_map(|split| split.other.tabs.iter());
        self.half.tabs.iter().chain(other)
    }

    /// Whether the view is split, as a tab's menu asks.
    pub(super) fn is_split(&self) -> bool {
        self.split.is_some()
    }

    /// The two halves with the edge between them, the other one quiet and used on any click in
    /// it. `half` draws the half used last.
    pub(super) fn render_halves(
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

#[cfg(test)]
pub(super) mod tests {
    use std::{
        path::{Path, PathBuf},
        sync::Arc,
    };

    use gpui::{TestAppContext, VisualTestContext};
    use model::{
        FileKey, Source, Terminals,
        fixtures::{FakePty, TARKKA_ROOT},
    };

    use super::{super::tabs::Tabs, *};
    use crate::test_support::{click, project_window_on};

    /// A project window with its first three uncommitted files open, the third selected, and
    /// their paths.
    pub(in crate::project) async fn three_open(
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectView>, Vec<PathBuf>, &mut VisualTestContext) {
        let (view, _, _, cx) = project_window_on(Default::default(), TARKKA_ROOT, cx).await;
        let paths = view.update(cx, |view, cx| {
            let paths: Vec<PathBuf> = (view.changes(cx).uncommitted.iter())
                .map(|file| file.path.clone())
                .collect();
            for path in &paths[..3] {
                view.select(uncommitted(path), None, cx);
            }
            paths
        });
        cx.run_until_parked();
        (view, paths, cx)
    }

    fn uncommitted(path: &Path) -> FileKey {
        FileKey {
            source: Source::Uncommitted,
            path: path.to_path_buf(),
        }
    }

    fn split(view: &Entity<ProjectView>, at: usize, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| {
            view.split_tab(at, Side::Right, window, cx)
        });
        cx.run_until_parked();
    }

    /// The paths of the files open in the half used last, and in the other half.
    pub(in crate::project) fn halves(
        view: &Entity<ProjectView>,
        cx: &mut VisualTestContext,
    ) -> [Vec<PathBuf>; 2] {
        view.read_with(cx, |view, _| {
            let paths = |tabs: &Tabs| {
                let files = tabs.iter().filter_map(|tab| match tab {
                    Tab::File(file) => Some(file.key.path.clone()),
                    Tab::Item(_) => None,
                });
                files.collect::<Vec<_>>()
            };
            let other = view.split.as_ref().map(|split| paths(&split.other.tabs));
            [paths(&view.half.tabs), other.unwrap_or_default()]
        })
    }

    /// The file the editor of the half used last shows.
    fn shown(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<PathBuf> {
        view.read_with(cx, |view, cx| {
            let document = view.half.editor.read(cx).document()?;
            Some(document.read(cx).key().path.clone())
        })
    }

    #[gpui::test]
    async fn splitting_moves_the_tab_into_a_new_half_that_s_used(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        let [used, other] = halves(&view, cx);
        assert_eq!(used, [paths[2].clone()]);
        assert_eq!(other, paths[..2]);
        assert_eq!(shown(&view, cx), Some(paths[2].clone()));
        // The half left shows the tab it showed before.
        view.update(cx, |view, _| view.swap_halves());
        assert_eq!(shown(&view, cx), Some(paths[1].clone()));
    }

    #[gpui::test]
    async fn a_lone_tab_doesn_t_split_its_half(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        view.update_in(cx, |view, window, cx| {
            view.close_tab(0, window, cx);
            view.close_tab(0, window, cx);
        });
        split(&view, 0, cx);
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
        assert_eq!(halves(&view, cx)[0], [paths[2].clone()]);
    }

    #[gpui::test]
    async fn moving_a_half_s_only_tab_joins_the_halves(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        view.update_in(cx, |view, window, cx| {
            view.move_to_other_half(0, None, window, cx)
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
        let [used, _] = halves(&view, cx);
        assert_eq!(used, [&paths[0], &paths[1], &paths[2]].map(Clone::clone));
        assert_eq!(shown(&view, cx), Some(paths[2].clone()));
        let focused = view.update_in(cx, |view, window, cx| {
            view.half.editor.focus_handle(cx).is_focused(window)
        });
        assert!(focused);
    }

    #[gpui::test]
    async fn a_tab_moves_to_the_other_half_and_shows_there(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        view.update_in(cx, |view, window, cx| {
            view.use_other_half(cx);
            view.move_to_other_half(0, None, window, cx)
        });
        cx.run_until_parked();
        let [used, other] = halves(&view, cx);
        assert_eq!(used, [paths[2].clone(), paths[0].clone()]);
        assert_eq!(other, [paths[1].clone()]);
        assert_eq!(shown(&view, cx), Some(paths[0].clone()));
    }

    #[gpui::test]
    async fn closing_the_last_tab_in_a_half_gives_the_other_the_whole_view(
        cx: &mut TestAppContext,
    ) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        view.update_in(cx, |view, window, cx| view.close_tab(0, window, cx));
        cx.run_until_parked();
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
        assert_eq!(halves(&view, cx)[0], paths[..2]);
        assert_eq!(shown(&view, cx), Some(paths[1].clone()));
    }

    #[gpui::test]
    async fn the_focus_goes_to_the_half_left_when_its_own_half_is_joined_away(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = three_open(cx).await;
        split(&view, 2, cx);
        view.update_in(cx, |view, window, cx| view.close_tab(0, window, cx));
        cx.run_until_parked();
        let focused = view.update_in(cx, |view, window, cx| {
            view.half.editor.focus_handle(cx).is_focused(window)
        });
        assert!(focused);
    }

    #[gpui::test]
    async fn turning_tabs_off_joins_the_halves(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        cx.update(|_, cx| TABS.set(TabsMode::Off, cx));
        cx.run_until_parked();
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
        let [used, _] = halves(&view, cx);
        assert_eq!(used, [&paths[2], &paths[0], &paths[1]].map(Clone::clone));
        assert_eq!(shown(&view, cx), Some(paths[2].clone()));
    }

    #[gpui::test]
    async fn a_terminal_in_the_other_half_shows_there_rather_than_in_a_new_tab(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = three_open(cx).await;
        cx.update(|_, cx| {
            let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
            Terminals::set_global(terminals, cx);
        });
        view.update_in(cx, |view, window, cx| view.open_terminal(window, cx));
        cx.run_until_parked();
        let terminal = view.read_with(cx, |view, cx| view.shown_terminal(cx).unwrap());
        split(&view, 3, cx);
        let focused = view.update_in(cx, |view, window, cx| {
            view.shown_focus(cx).is_focused(window)
        });
        assert!(focused, "the terminal moved with the focus");

        view.update(cx, |view, cx| view.use_other_half(cx));
        view.update_in(cx, |view, window, cx| {
            view.show_terminal(terminal.clone(), window, cx)
        });
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            let items = view.tabs_of_both_halves();
            assert_eq!(items.filter(|tab| matches!(tab, Tab::Item(_))).count(), 1);
            assert_eq!(view.shown_terminal(cx), Some(terminal));
        });
    }

    #[gpui::test]
    async fn closing_every_tab_of_the_other_half_keeps_this_one(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        let gone = paths[..2].to_vec();
        view.update(cx, |view, cx| {
            let gone = |tab: &Tab, _: &gpui::App| {
                matches!(tab.id(), TabId::File(key) if gone.contains(&key.path))
            };
            view.close_tabs(gone, cx)
        });
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
        assert_eq!(halves(&view, cx)[0], [paths[2].clone()]);
        assert_eq!(shown(&view, cx), Some(paths[2].clone()));
    }

    #[gpui::test]
    async fn a_file_shows_in_its_half_or_else_in_the_half_used_last(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        view.update(cx, |view, cx| view.select(uncommitted(&paths[0]), None, cx));
        cx.run_until_parked();
        assert_eq!(halves(&view, cx)[0], paths[..2]);
        assert_eq!(shown(&view, cx), Some(paths[0].clone()));
        view.update(cx, |view, cx| view.select(uncommitted(&paths[3]), None, cx));
        cx.run_until_parked();
        let [used, other] = halves(&view, cx);
        assert_eq!(used, [&paths[0], &paths[1], &paths[3]].map(Clone::clone));
        assert_eq!(other, [paths[2].clone()]);
    }

    #[gpui::test]
    async fn a_click_in_the_other_half_uses_it(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        split(&view, 2, cx);
        let left = cx.debug_bounds("first-half").expect("the halves are drawn");
        click(cx, left.center());
        cx.run_until_parked();
        assert_eq!(halves(&view, cx)[0], paths[..2]);
        assert_eq!(shown(&view, cx), Some(paths[1].clone()));
    }

    #[gpui::test]
    async fn the_edge_drags_until_a_half_is_at_its_narrowest(cx: &mut TestAppContext) {
        let (view, _, cx) = three_open(cx).await;
        split(&view, 2, cx);
        let share = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.split.as_ref().unwrap().share)
        };
        let (size, least) = view.update_in(cx, |view, window, _| {
            let bounds = view.split.as_ref().unwrap().bounds.get();
            (bounds.size.width, NARROWEST.to_pixels(window.rem_size()))
        });
        view.update_in(cx, |view, window, cx| view.drag_edge(-size, window, cx));
        assert_eq!(share(cx), least / size);
        view.update_in(cx, |view, window, cx| view.drag_edge(size, window, cx));
        assert_eq!(share(cx), (size - least) / size);
    }
}
