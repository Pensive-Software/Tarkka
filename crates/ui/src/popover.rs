//! A popover a view shows, such as a menu or a dialog: focused while it's open, closed by Escape,
//! a click outside it, losing the focus or a scroll under it, and handing the focus back when it
//! closes.

use components::{MENU_CONTEXT, Opened};
use gpui::{
    AnyElement, App, Context, FocusHandle, Focusable, MouseButton, Point, ScrollEvent,
    Subscription, Window, actions, anchored, deferred, div, prelude::*,
};
use settings::Scope;

use crate::{focus_back::FocusBack, key_binding, palette::scrim, view_callback};

actions!(popover, [ClosePopover]);

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([key_binding("escape", ClosePopover, Some(MENU_CONTEXT), cx)]);
}

/// The one popover a view has open, if any, and what it's open on.
pub(crate) struct Popover<K> {
    open: Option<Open<K>>,
}

struct Open<K> {
    key: K,
    focus: FocusHandle,
    back: FocusBack,
    highlighted: Option<usize>,
    /// Closes it when something outside it takes the focus, or when it's no longer drawn.
    _blurred: Subscription,
}

impl<K> Default for Popover<K> {
    fn default() -> Self {
        Self { open: None }
    }
}

impl<K> Popover<K> {
    /// What it's open on, and how it shows.
    pub fn shown(&self) -> Option<(&K, Opened)> {
        let open = self.open.as_ref()?;
        let opened = Opened {
            focus: Some(open.focus.clone()),
            highlighted: open.highlighted,
        };
        Some((&open.key, opened))
    }

    /// What it's open on.
    pub fn key(&self) -> Option<&K> {
        self.open.as_ref().map(|open| &open.key)
    }

    /// How it shows, while it's open on `key`.
    pub fn opened(&self, key: &K) -> Option<Opened>
    where
        K: PartialEq,
    {
        let (open_on, opened) = self.shown()?;
        (open_on == key).then_some(opened)
    }

    /// Fills the row at `highlighted` as if the pointer were on it, for a mock.
    #[cfg(feature = "mocks")]
    pub fn highlight(&mut self, highlighted: Option<usize>) {
        if let Some(open) = &mut self.open {
            open.highlighted = highlighted;
        }
    }
}

/// A view that shows a popover open on a `K`, and implements this once for each kind it shows.
/// Its own focus is where the focus goes when the popover closes and whatever had it before is
/// gone.
pub(crate) trait PopoverHost<K: 'static>: Focusable + Sized + 'static {
    fn popover(&mut self) -> &mut Popover<K>;

    /// Opens the popover on `key` and focuses it, in place of any already open.
    fn open_popover(&mut self, key: K, window: &mut Window, cx: &mut Context<Self>) {
        let back = match self.popover().open.take() {
            Some(open) => open.back,
            None => FocusBack::remember(window, cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let blurred = cx.on_focus_out(&focus, window, |view, _, window, cx| {
            PopoverHost::<K>::close_popover(view, window, cx)
        });
        self.popover().open = Some(Open {
            key,
            focus,
            back,
            highlighted: None,
            _blurred: blurred,
        });
        cx.notify();
    }

    /// Closes the popover. While it or a field in it has the focus, the focus goes back to what
    /// had it before, or to this view when that's gone.
    fn close_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.popover().open.take() else {
            return;
        };
        if open.focus.contains_focused(window, cx) && !open.back.give_back(window, cx) {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
    }
}

/// Closes the popover on Escape, for any element the popover is drawn inside.
pub(crate) fn close_on_escape<K: 'static, V: PopoverHost<K>>(
    cx: &Context<V>,
) -> impl Fn(&ClosePopover, &mut Window, &mut App) + 'static {
    cx.listener(|view: &mut V, _: &ClosePopover, window, cx| view.close_popover(window, cx))
}

/// Closes the popover, for a click outside it or a row picked.
pub(crate) fn dismiss<K: 'static, V: PopoverHost<K>>(
    cx: &Context<V>,
) -> impl Fn(&mut Window, &mut App) + 'static {
    view_callback(cx, <V as PopoverHost<K>>::close_popover)
}

/// `dialog` over the whole window, on the scrim, as the popover open as `opened`. Escape or a
/// click beside the dialog closes it.
pub(crate) fn modal<K: 'static, V: PopoverHost<K>>(
    dialog: impl IntoElement,
    opened: Opened,
    scope: Scope,
    window: &Window,
    cx: &Context<V>,
) -> AnyElement {
    let dismiss = dismiss::<K, V>(cx);
    let viewport = window.viewport_size();
    let layer = div()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .w(viewport.width)
        .h(viewport.height)
        .bg(scrim(scope, cx))
        .key_context(MENU_CONTEXT)
        .when_some(opened.focus, |layer, focus| layer.track_focus(&focus))
        .on_action(close_on_escape::<K, V>(cx))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
        .child(dialog);
    deferred(anchored().position(Point::default()).child(layer))
        .priority(3)
        .into_any_element()
}

/// Closes the popover when what it's anchored to scrolls, for the scroll container's wheel.
pub(crate) fn close_on_scroll<K: 'static, V: PopoverHost<K>>(
    cx: &Context<V>,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    let close = dismiss::<K, V>(cx);
    move |_, window, cx| close(window, cx)
}

#[cfg(test)]
mod tests;
