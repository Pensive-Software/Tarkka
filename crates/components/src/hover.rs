//! Hover that a component knows about as it renders, for text that fades into its hover fill.

use gpui::{App, ElementId, Entity, StatefulInteractiveElement, Window};

use crate::child_id;

/// Whether the pointer is on the element with `id`, which keeps this with
/// [`TracksHover::track_hover`].
pub(crate) fn hover_state(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<bool> {
    window.use_keyed_state(child_id(id, "hovered"), cx, |_, _| false)
}

pub(crate) trait TracksHover: StatefulInteractiveElement {
    /// Keeps `hovered` true while the pointer is on this.
    fn track_hover(self, hovered: Entity<bool>) -> Self {
        self.on_hover(move |over, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *over;
                cx.notify();
            })
        })
    }
}

impl<E: StatefulInteractiveElement> TracksHover for E {}
