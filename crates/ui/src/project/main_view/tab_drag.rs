//! Where a dragged tab lands: at a place in either half's row, or in a new half when it's dropped
//! on an edge of the main view.

use std::time::Duration;

use components::DraggedTab;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, DragMoveEvent, ElementId, Entity,
    Pixels, Point, Window, div, prelude::*, relative,
};
use theme::{ActiveTheme, dp};

use super::{split::Side, tabs::TabId};
use crate::editor::Editor;
use crate::project::ProjectView;

/// How far in from each edge of the main view a dropped tab splits it, as a share of the main
/// view's width or height.
const BAND: f32 = 0.2;
/// How long the half a drop would make takes to light up.
const LIGHT: Duration = Duration::from_millis(120);

/// The tab being dragged, kept by what it holds since its row can change under the drag.
#[derive(Default)]
pub(in crate::project) struct TabDrag {
    lifted: Option<TabId>,
    /// The half dropping it would split off, while it's over an edge of the main view.
    zone: Option<Side>,
}

impl ProjectView {
    /// The id of the tab row of the half `editor` shows, which tells the halves' rows apart.
    pub(in crate::project) fn tab_bar_id(editor: &Entity<Editor>) -> ElementId {
        ElementId::NamedInteger("tabs".into(), editor.entity_id().as_u64())
    }

    /// Keeps the tab `id` as the one being dragged, which leaves its row while it's held.
    pub(in crate::project) fn lift_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.tab_drag.lifted = Some(id);
        cx.notify();
    }

    /// Where the tab being dragged is in the half used last, while it's there.
    pub(in crate::project) fn held_tab(&self) -> Option<usize> {
        let lifted = self.tab_drag.lifted.as_ref()?;
        self.half.tabs.position(lifted)
    }

    /// Forgets the tab being dragged once the drag ended without a drop here.
    pub(in crate::project) fn forget_ended_tab_drag(&mut self, cx: &App) {
        if !cx.has_active_drag() && self.tab_drag.lifted.is_some() {
            self.tab_drag = TabDrag::default();
        }
    }

    /// Moves the tab being dragged to `at` among the tabs the row of the half `onto` showed, from
    /// that row or the other half's, and uses that half. Nothing moves if it closed in the drag.
    pub(in crate::project) fn drop_tab(
        &mut self,
        onto: &Entity<Editor>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = std::mem::take(&mut self.tab_drag).lifted else {
            return;
        };
        self.use_half_with(&id);
        let Some(from) = self.half.tabs.position(&id) else {
            return;
        };
        if self.half.editor != *onto {
            return self.move_to_other_half(from, Some(at), window, cx);
        }
        let at = self.half.tabs.move_to(from, at);
        self.select_tab(at, cx);
    }

    /// Lights the half a tab dropped where it's dragged would split off, while the main view has
    /// one half with a tab to spare.
    pub(in crate::project) fn follow_drag_over_content(
        &mut self,
        event: &DragMoveEvent<DraggedTab>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let splits = !self.is_split() && self.half.tabs.len() > 1 && self.held_tab().is_some();
        let zone = splits
            .then(|| side_at(event.bounds, event.event.position))
            .flatten();
        if zone != self.tab_drag.zone {
            self.tab_drag.zone = zone;
            cx.notify();
        }
    }

    /// Splits the main view on a tab dropped on one of its edges.
    pub(in crate::project) fn drop_on_content(
        &mut self,
        _: &DraggedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.held_tab();
        if let (Some(side), Some(at)) = (std::mem::take(&mut self.tab_drag).zone, at) {
            self.split_tab(at, side, window, cx);
        }
    }

    /// The half a tab dropped in the band under the pointer would make, drawn over the main view.
    pub(in crate::project) fn render_split_zone(&self, cx: &App) -> Option<AnyElement> {
        let side = self.tab_drag.zone?;
        let colors = &cx.theme().colors;
        let zone = div()
            .debug_selector(|| "split-zone".into())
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
    pub(in crate::project) fn show_split_zone(&mut self, side: Side) {
        self.tab_drag.zone = Some(side);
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
mod tests {
    use gpui::{point, size};

    use super::*;
    use crate::test_support::px;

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
