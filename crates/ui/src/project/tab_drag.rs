//! Where a dragged tab lands: at a place in either half's row, or in a new half when it's dropped
//! on an edge of the main view.

use std::time::Duration;

use components::DraggedTab;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, DragMoveEvent, ElementId, Entity,
    Pixels, Point, Window, div, prelude::*, relative,
};
use theme::{ActiveTheme, dp};

use super::{ProjectView, split::Side};
use crate::editor::Editor;

/// How far in from each edge of the main view a dropped tab splits it, as a share of the main
/// view's width or height.
const BAND: f32 = 0.2;
/// How long the half a drop would make takes to light up.
const LIGHT: Duration = Duration::from_millis(120);

impl ProjectView {
    /// The id of the tab row of the half `editor` shows, which tells a dragged tab's half apart.
    pub(super) fn tab_bar_id(editor: &Entity<Editor>) -> ElementId {
        ElementId::NamedInteger("tabs".into(), editor.entity_id().as_u64())
    }

    /// Moves `dragged` to `at` among the tabs the row of the half `onto` showed, from that row or
    /// the other half's, and uses that half.
    pub(super) fn drop_tab(
        &mut self,
        dragged: &DraggedTab,
        onto: &Entity<Editor>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.split_zone = None;
        if !self.use_half_of_bar(&dragged.bar) {
            return;
        }
        if self.half.editor != *onto {
            return self.move_to_other_half(dragged.index, Some(at), window, cx);
        }
        self.half.tabs.move_to(dragged.index, at);
        self.select_tab(at, cx);
    }

    /// Lights the half a tab dropped where it's dragged would split off, while the main view has
    /// one half with a tab to spare.
    pub(super) fn follow_drag_over_content(
        &mut self,
        event: &DragMoveEvent<DraggedTab>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let splits = !self.is_split() && self.half.tabs.len() > 1;
        let zone = splits
            .then(|| side_at(event.bounds, event.event.position))
            .flatten();
        if zone != self.split_zone {
            self.split_zone = zone;
            cx.notify();
        }
    }

    /// Splits the main view on a tab dropped on one of its edges.
    pub(super) fn drop_on_content(
        &mut self,
        dragged: &DraggedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.split_zone.take() else {
            return;
        };
        if Self::tab_bar_id(&self.half.editor) == dragged.bar {
            self.split_tab(dragged.index, side, window, cx);
        }
    }

    /// The half a tab dropped in the band under the pointer would make, drawn over the main view.
    pub(super) fn render_split_zone(&self, cx: &App) -> Option<AnyElement> {
        let side = self.split_zone?;
        let colors = &cx.theme().colors;
        let zone = div()
            .absolute()
            .p(dp(4.))
            .map(|zone| match side {
                Side::Left => zone.left_0().top_0().bottom_0().w(relative(0.5)),
                Side::Right => zone.right_0().top_0().bottom_0().w(relative(0.5)),
                Side::Top => zone.left_0().right_0().top_0().h(relative(0.5)),
                Side::Bottom => zone.left_0().right_0().bottom_0().h(relative(0.5)),
            })
            .child(
                div()
                    .size_full()
                    .rounded(cx.density().radius_md)
                    .border_1()
                    .border_color(colors.accent_border)
                    .bg(colors.accent_subtle),
            )
            .with_animation(
                ElementId::NamedInteger("split-zone".into(), side as u64),
                Animation::new(LIGHT),
                |zone, delta| zone.opacity(delta),
            );
        Some(zone.into_any_element())
    }

    /// Shows the half a tab dropped on the main view's `side` would make, as if one were dragged
    /// there.
    #[cfg(feature = "mocks")]
    pub(super) fn show_split_zone(&mut self, side: Side) {
        self.split_zone = Some(side);
    }
}

/// The edge of `bounds` whose band `pointer` is in, or the nearest of two in a corner.
fn side_at(bounds: Bounds<Pixels>, pointer: Point<Pixels>) -> Option<Side> {
    if !bounds.contains(&pointer) {
        return None;
    }
    let across = (pointer.x - bounds.left()) / bounds.size.width;
    let down = (pointer.y - bounds.top()) / bounds.size.height;
    let depths = [
        (Side::Left, across),
        (Side::Right, 1. - across),
        (Side::Top, down),
        (Side::Bottom, 1. - down),
    ];
    let bands = depths.into_iter().filter(|(_, depth)| *depth < BAND);
    bands
        .min_by(|(_, one), (_, other)| one.total_cmp(other))
        .map(|(side, _)| side)
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests place the pointer in pixels"
)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext, point, px, size};

    use super::{
        super::split::tests::{halves, three_open},
        *,
    };
    use crate::test_support::drag;

    /// Where the row of the half `editor` shows is drawn.
    fn bar(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let id = ProjectView::tab_bar_id(editor);
        let selector = format!("tab-bar-{id}").leak();
        let bar = cx.debug_bounds(selector);
        bar.expect("the half's tabs are drawn")
    }

    /// A point `depth` in from the right edge of the main view, halfway down its content.
    fn right_edge(
        view: &Entity<ProjectView>,
        depth: f32,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        let editor = view.read_with(cx, |view, _| view.half.editor.clone());
        let bar = bar(&editor, cx);
        let bottom = cx.update(|window, _| window.viewport_size().height);
        let x = bar.right() - bar.size.width * depth;
        point(x, (bar.bottom() + bottom) / 2.)
    }

    /// Drags the first tab of the only row drawn to `to`.
    fn drag_first_tab(to: Point<Pixels>, cx: &mut VisualTestContext) {
        let tab = cx.debug_bounds("tab-0").expect("the tab is drawn");
        drag(cx, tab.center(), to);
    }

    #[gpui::test]
    async fn a_tab_dragged_along_its_row_takes_its_place(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        let past = cx.debug_bounds("tab-1").expect("the tab is drawn").right();
        let row = cx
            .debug_bounds("tab-0")
            .expect("the tab is drawn")
            .center()
            .y;
        drag_first_tab(point(past - px(4.), row), cx);
        let order = [paths[1].clone(), paths[0].clone(), paths[2].clone()];
        assert_eq!(halves(&view, cx), [order.to_vec(), vec![]]);
        assert_eq!(
            view.read_with(cx, |view, _| view.half.tabs.selected_index()),
            Some(1)
        );
    }

    #[gpui::test]
    async fn a_tab_dropped_on_an_edge_splits_toward_it(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        let edge = right_edge(&view, 0.1, cx);
        drag_first_tab(edge, cx);
        assert_eq!(
            halves(&view, cx),
            [vec![paths[0].clone()], paths[1..3].to_vec()]
        );
        let editor = view.read_with(cx, |view, _| view.half.editor.clone());
        assert!(
            bar(&editor, cx).left() > edge.x / 2.,
            "the new half is on the right"
        );
        assert_eq!(view.read_with(cx, |view, _| view.split_zone), None);
    }

    #[gpui::test]
    async fn a_tab_dropped_past_the_band_stays_in_its_row(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        let middle = right_edge(&view, 0.5, cx);
        drag_first_tab(middle, cx);
        assert_eq!(halves(&view, cx), [paths[..3].to_vec(), vec![]]);
    }

    #[gpui::test]
    async fn a_lone_tab_dropped_on_an_edge_stays_where_it_is(cx: &mut TestAppContext) {
        let (view, paths, cx) = three_open(cx).await;
        view.update_in(cx, |view, window, cx| {
            view.close_tab(0, window, cx);
            view.close_tab(0, window, cx);
        });
        cx.run_until_parked();
        let edge = right_edge(&view, 0.1, cx);
        drag_first_tab(edge, cx);
        assert_eq!(halves(&view, cx), [vec![paths[2].clone()], vec![]]);
    }

    #[gpui::test]
    async fn a_half_s_only_tab_dragged_into_the_other_row_joins_the_halves(
        cx: &mut TestAppContext,
    ) {
        let (view, paths, cx) = three_open(cx).await;
        let other = view.read_with(cx, |view, _| view.half.editor.clone());
        view.update_in(cx, |view, window, cx| {
            view.split_tab(2, Side::Right, window, cx)
        });
        cx.run_until_parked();
        let lone = view.read_with(cx, |view, _| view.half.editor.clone());
        let (lone, other) = (bar(&lone, cx), bar(&other, cx));
        let from = point(lone.left() + px(24.), lone.center().y);
        drag(cx, from, point(other.left() + px(4.), other.center().y));
        let order = [paths[2].clone(), paths[0].clone(), paths[1].clone()];
        assert_eq!(halves(&view, cx), [order.to_vec(), vec![]]);
        assert!(view.read_with(cx, |view, _| view.split.is_none()));
    }

    #[test]
    fn the_outer_fifth_of_each_edge_splits_toward_it() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(1000.), px(500.)));
        let at = |x: f32, y: f32| side_at(bounds, point(px(x), px(y)));
        assert_eq!(at(150., 300.), Some(Side::Left));
        assert_eq!(at(1050., 300.), Some(Side::Right));
        assert_eq!(at(600., 120.), Some(Side::Top));
        assert_eq!(at(600., 500.), Some(Side::Bottom));
        assert_eq!(at(600., 300.), None);
        assert_eq!(at(320., 300.), None, "past the band");
        assert_eq!(at(50., 300.), None, "outside the main view");
        // In a corner, the edge the pointer is nearer to as a share of the main view.
        assert_eq!(at(110., 140.), Some(Side::Left));
    }
}
