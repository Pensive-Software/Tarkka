//! The gear at the foot of every view's rail, which opens and closes Settings.

use components::{IconName, RailButton};
use gpui::{AnyElement, App, Context, EventEmitter, Window, div, prelude::*};

/// The window opens Settings, or closes it when it's open. With Ctrl (Cmd on macOS) held, it opens
/// Settings in a new window instead.
pub(crate) struct GearClicked {
    pub new_window: bool,
}

/// `open` fills the gear, as Settings does to show where you are, and `named` puts its name beside
/// it.
pub(crate) fn rail_gear<V: EventEmitter<GearClicked>>(
    open: bool,
    named: bool,
    cx: &Context<V>,
) -> AnyElement {
    let view = cx.entity().downgrade();
    div()
        .id("gear")
        .debug_selector(|| "settings".into())
        // A press leaves the keyboard focus where it was, as Ctrl comma does, so Settings gives it
        // back there when it closes.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .child(Gear { open, named })
        .on_click(move |event, _, cx| {
            let new_window = event.modifiers().secondary(cx);
            view.update(cx, |_, cx| cx.emit(GearClicked { new_window }))
                .ok();
        })
        .into_any_element()
}

#[derive(IntoElement)]
struct Gear {
    open: bool,
    named: bool,
}

impl RenderOnce for Gear {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state("gear-hovered", cx, |_, _| false);
        RailButton::new("gear-button", IconName::Settings, "Settings")
            .filled(self.open)
            .named(self.named)
            .hovered(*hovered.read(cx))
            .on_hover(move |on, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = on;
                    cx.notify();
                })
            })
    }
}
