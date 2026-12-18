//! Draws a view again a second after it last drew, while it shows a time that moves, such as how
//! long a run has gone.

use std::time::Duration;

use gpui::{Context, Task};

#[derive(Default)]
pub(crate) struct Ticking(Option<Task<()>>);

impl Ticking {
    /// Call on each draw. While `moving`, the view draws again in a second, or sooner if
    /// something else draws it.
    pub(crate) fn tick_while<V: 'static>(&mut self, moving: bool, cx: &mut Context<V>) {
        self.0 = moving.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
        });
    }
}
