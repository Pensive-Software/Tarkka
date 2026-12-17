//! A strip along the inside of a panel's right or bottom edge that resizes the panel when dragged,
//! and asks to reset it on a double-click. The edge lights up blue under the pointer and while
//! dragged.

use gpui::{App, Context, CursorStyle, ElementId, Empty, Pixels, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, dp};

use crate::Callback;

/// How far in from the edge the pointer can grab it.
const GRAB: Dp = dp(6.);
/// How wide the lit edge is.
const LINE: Dp = dp(2.);
const GROUP: &str = "resize-handle";

#[derive(IntoElement)]
pub struct ResizeHandle {
    id: ElementId,
    bottom: bool,
    lit: bool,
    on_resize: Option<Callback<Pixels>>,
    on_reset: Option<Callback<()>>,
}

/// The handle a drag started on. Every handle hears every drag's moves, so each checks it's its own.
#[derive(Clone)]
struct Dragged(ElementId);

impl Render for Dragged {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl ResizeHandle {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            bottom: false,
            lit: false,
            on_resize: None,
            on_reset: None,
        }
    }

    /// Puts it on the bottom edge instead of the right.
    pub fn bottom(mut self) -> Self {
        self.bottom = true;
        self
    }

    /// Lights the edge as the pointer does.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// Called while it's dragged, with how far past the edge the pointer is: right of it, or below
    /// it on the bottom edge. Negative is left or above.
    pub fn on_resize(mut self, handler: impl Fn(Pixels, &mut Window, &mut App) + 'static) -> Self {
        self.on_resize = Some(std::rc::Rc::new(handler));
        self
    }

    /// Called on a double-click.
    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(crate::callback(handler));
        self
    }
}

impl RenderOnce for ResizeHandle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let accent = cx.theme().colors.accent_solid;
        let id = self.id.clone();
        let selector = self.id.to_string();
        let bottom = self.bottom;
        let handle = div()
            .id(self.id.clone())
            .debug_selector(|| selector)
            .group(GROUP)
            .occlude()
            .absolute()
            .right_0()
            .bottom_0()
            .flex()
            .justify_end();
        let handle = if bottom {
            handle
                .left_0()
                .h(GRAB)
                .flex_col()
                .cursor(CursorStyle::ResizeUpDown)
        } else {
            handle.top_0().w(GRAB).cursor(CursorStyle::ResizeLeftRight)
        };
        let line = if bottom {
            div().w_full().h(LINE)
        } else {
            div().h_full().w(LINE)
        };
        handle
            .on_drag(Dragged(self.id), |dragged, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| dragged.clone())
            })
            .when_some(self.on_resize, |handle, handler| {
                handle.on_drag_move::<Dragged>(move |event, window, cx| {
                    if event.drag(cx).0 == id {
                        let past = if bottom {
                            event.event.position.y - event.bounds.bottom()
                        } else {
                            event.event.position.x - event.bounds.right()
                        };
                        handler(past, window, cx);
                    }
                })
            })
            .when_some(self.on_reset, |handle, handler| {
                handle.on_click(move |event, window, cx| {
                    if event.click_count() == 2 {
                        handler((), window, cx);
                    }
                })
            })
            .child(
                line.when(self.lit, |line| line.bg(accent))
                    .group_hover(GROUP, |line| line.bg(accent))
                    .group_drag_over::<Dragged>(GROUP, |line| line.bg(accent)),
            )
    }
}

/// A stand-in panel with a handle on its right edge, or its bottom one.
#[cfg(feature = "mocks")]
#[derive(IntoElement)]
struct MockPanel {
    bottom: bool,
    lit: bool,
}

#[cfg(feature = "mocks")]
impl RenderOnce for MockPanel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let handle = ResizeHandle::new("handle").lit(self.lit);
        div()
            .relative()
            .w(dp(160.))
            .h(dp(96.))
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .map(|panel| match self.bottom {
                true => panel.border_b_1().child(handle.bottom()),
                false => panel.border_r_1().child(handle),
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("resize_handle", "gallery", || {
            let panels = |bottom| {
                [("At rest", false), ("Lit", true)]
                    .map(|(label, lit)| (label, MockPanel { bottom, lit }.into_any_element()))
            };
            crate::Gallery::new("ResizeHandle")
                .section("Right edge", panels(false))
                .section("Bottom edge", panels(true))
                .into_any_element()
        })
        .size(480., 420.),
    ]
}
