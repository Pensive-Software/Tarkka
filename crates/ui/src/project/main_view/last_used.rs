//! Notes when the user last did something in the main view, so what opens there on its own can
//! tell whether they've left it alone.

use std::time::SystemTime;

use gpui::{
    App, Context, DispatchPhase, HitboxBehavior, MouseDownEvent, ScrollEvent, Subscription, Window,
    canvas, prelude::*,
};
use model::Runs;

use super::MainView;

impl MainView {
    pub(super) fn left_alone_since(&self, time: SystemTime) -> bool {
        self.used.is_none_or(|used| used <= time)
    }

    /// Call this where the user opens something in the main view from outside it.
    pub(super) fn note_use(&mut self, cx: &mut Context<Self>) {
        self.used = Some(Runs::global(cx).read(cx).now());
    }

    pub(super) fn note_keys(cx: &mut Context<Self>) -> Subscription {
        cx.observe_keystrokes(|this, _, window, cx| {
            if this.has_keyboard(window, cx) {
                this.note_use(cx);
            }
        })
    }

    /// Whether keys go to what the half used last shows, rather than to a panel or a dialog.
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let shown = self.shown_focus(cx);
        shown != self.focus_handle && shown.contains_focused(window, cx)
    }

    /// A layer that notes clicks and scrolling, and leaves them to what's under it. Put it after
    /// what it covers, in a parent it fills.
    pub(super) fn pointer_layer(cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                // What's under it stops these as they bubble, so it notes them on the way in.
                window.on_mouse_event({
                    let (view, hitbox) = (view.clone(), hitbox.clone());
                    move |_: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && hitbox.is_hovered(window) {
                            view.update(cx, |this, cx| this.note_use(cx)).ok();
                        }
                    }
                });
                window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && hitbox.should_handle_scroll(window) {
                        view.update(cx, |this, cx| this.note_use(cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
