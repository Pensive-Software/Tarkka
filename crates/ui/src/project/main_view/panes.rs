//! Two panes beside each other, or one above the other, and the edge that's dragged between them.

use std::{cell::Cell, rc::Rc};

use components::ResizeHandle;
use gpui::{AnyElement, Bounds, Context, Pixels, Window, canvas, div, prelude::*, relative};
use theme::{ActiveTheme, Dp, dp};

use super::MainView;
use crate::{view_callback, view_callback_with};

/// The narrowest a pane drags to beside the other.
const NARROWEST: Dp = dp(240.);
/// The shortest a pane drags to above or below the other.
const SHORTEST: Dp = dp(160.);

pub(super) struct Edge {
    /// Whether the panes are one above the other, rather than side by side.
    pub down: bool,
    /// How much of the room the first pane takes.
    pub share: f32,
    /// Where the panes were last drawn, to turn a drag of the edge into a share.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Edge {
    pub fn new(down: bool) -> Self {
        Self {
            down,
            share: 0.5,
            bounds: Rc::default(),
        }
    }

    /// Measures from where the edge was drawn, and keeps each pane from getting too small.
    fn drag(&mut self, by: Pixels, window: &Window) {
        let bounds = self.bounds.get();
        let (size, least) = match self.down {
            true => (bounds.size.height, SHORTEST),
            false => (bounds.size.width, NARROWEST),
        };
        let least = least.to_pixels(window.rem_size());
        if size > least * 2. {
            let first = (size * self.share + by).max(least).min(size - least);
            self.share = first / size;
        }
    }

    /// `names` are the two panes' and the edge's, and `find` finds this edge again once it's
    /// dragged.
    pub fn render(
        &self,
        names: [&'static str; 3],
        [first, second]: [AnyElement; 2],
        find: impl Fn(&mut MainView) -> Option<&mut Edge> + Copy + 'static,
        cx: &mut Context<MainView>,
    ) -> AnyElement {
        let (down, share, bounds) = (self.down, self.share, self.bounds.clone());
        let fill = || div().flex().flex_1().min_w_0().min_h_0();
        let handle = ResizeHandle::new(names[2])
            .when(down, ResizeHandle::bottom)
            .on_resize(view_callback_with(
                cx,
                move |this: &mut MainView, by, window, cx| {
                    if let Some(edge) = find(this) {
                        edge.drag(by, window);
                        cx.notify();
                    }
                },
            ))
            .on_reset(view_callback(cx, move |this: &mut MainView, _, cx| {
                if let Some(edge) = find(this) {
                    edge.share = 0.5;
                    cx.notify();
                }
            }));
        let first = div()
            .id(names[0])
            .debug_selector(|| names[0].into())
            .relative()
            .flex()
            .flex_none()
            .min_w_0()
            .min_h_0()
            .border_color(cx.theme().colors.border_subtle)
            .map(|pane| match down {
                true => pane.w_full().h(relative(share)).border_b_1(),
                false => pane.h_full().w(relative(share)).border_r_1(),
            })
            .child(fill().child(first))
            .child(handle);
        let second = fill()
            .id(names[1])
            .debug_selector(|| names[1].into())
            .child(second);
        let measure = canvas(move |drawn, _, _| bounds.set(drawn), |_, (), _, _| {})
            .absolute()
            .inset_0();
        fill()
            .relative()
            .when(down, |panes| panes.flex_col())
            .child(measure)
            .child(first)
            .child(second)
            .into_any_element()
    }
}
