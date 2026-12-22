//! A row of the list under the panes, which is measured and never drawn.

use gpui::{
    AnyElement, App, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Window, div, prelude::*,
};
use theme::HAIRLINE;

use super::{ClosedPanes, RESULT};

impl ClosedPanes {
    /// A row of the list under the panes, there to be measured and not drawn.
    pub fn measured_row(cells: [Option<AnyElement>; 3]) -> impl IntoElement {
        let cells = cells.into_iter().enumerate().map(|(pane, cell)| {
            div()
                .flex_1()
                .min_w_0()
                .when(pane == RESULT, |cell| cell.pl(HAIRLINE))
                .when(pane != RESULT, |cell| cell.pl(Self::BAND))
                .children(cell)
        });
        LaidOut(div().flex().w_full().children(cells).into_any_element())
    }
}

/// Takes the room its element would, and leaves it out of the frame: an invisible one would still
/// draw what it defers, such as a card that hangs from it.
struct LaidOut(AnyElement);

impl IntoElement for LaidOut {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for LaidOut {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}
