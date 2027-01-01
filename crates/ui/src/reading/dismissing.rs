//! What Escape does: it closes one thing at a time, then leaves the page. And what a click outside a
//! form or the comments list does, which closes it.

use std::cell::Cell;

use gpui::{
    App, Bounds, Context, DispatchPhase, Focusable, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, Window, canvas, prelude::*,
};

use super::{Dismiss, ReadingEvent, ReadingView, comments::CommentId};

/// Something Escape closes.
pub(super) enum Open {
    Keys,
    /// The file search that has focus, or the list of files that's over the page.
    FilesList,
    /// The reply box that has focus.
    Reply(CommentId),
    Comments,
    Review,
    Merge,
    Writing,
    /// What a search left in the list of files.
    Search,
}

impl ReadingView {
    /// What Escape closes next. `None` when it leaves the page.
    pub(super) fn closes_next(&self, window: &Window, cx: &App) -> Option<Open> {
        let finding = self.find.focus_handle(cx).is_focused(window);
        if self.keys_open {
            Some(Open::Keys)
        } else if finding || self.list.open {
            Some(Open::FilesList)
        } else if let Some(id) = self.focused_reply_box(window, cx) {
            Some(Open::Reply(id))
        } else if self.comment_list.is_open() {
            Some(Open::Comments)
        } else if self.is_reviewing() {
            Some(Open::Review)
        } else if self.is_merge_open() {
            Some(Open::Merge)
        } else if self.escape_cancels_writing() {
            Some(Open::Writing)
        } else if self.is_finding(cx) {
            Some(Open::Search)
        } else {
            None
        }
    }

    pub(super) fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        match self.closes_next(window, cx) {
            Some(Open::Keys) => self.keys_open = false,
            Some(Open::FilesList) => self.close_list(window, cx),
            Some(Open::Reply(id)) => self.cancel_reply(id, window, cx),
            Some(Open::Comments) => self.close_comments(true, window, cx),
            Some(Open::Review) => self.close_review(cx),
            Some(Open::Merge) => self.close_merge(cx),
            Some(Open::Writing) => self.cancel_writing(window, cx),
            Some(Open::Search) => self.stop_finding(cx),
            None if self.came_from.is_some() => cx.emit(ReadingEvent::Left),
            None => cx.propagate(),
        }
        cx.notify();
    }

    /// Goes in what's open over the page, and closes it on a click outside it. The press decides, but
    /// what it's on may move once that's closed, so it closes on the release.
    pub(super) fn closes_outside(cx: &Context<Self>) -> impl IntoElement + use<> {
        let pressed = cx.weak_entity();
        let released = pressed.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let inside = bounds.contains(&event.position);
                        pressed
                            .update(cx, |this, cx| this.press(event, inside, window, cx))
                            .ok();
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        released
                            .update(cx, |this, cx| this.release(window, cx))
                            .ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn press(
        &mut self,
        event: &MouseDownEvent,
        inside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pressed_outside = !inside && self.is_outside(event.position);
        if self.pressed_outside {
            if self.focused_reply_box(window, cx).is_some() {
                window.focus(&self.focus_handle, cx);
            }
            if event.button != MouseButton::Left {
                self.release(window, cx);
            }
        }
    }

    /// Closes what the press was outside of. The page stays where it is, since the click may be on it.
    pub(super) fn release(&mut self, window: &Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pressed_outside) {
            self.close_forms(cx);
            self.close_comments(false, window, cx);
        }
    }

    /// Whether `position`, beside what's open over the page, is on nothing that belongs to it. An image
    /// opens over all of them. The comments list has its button, the bar that steps through it and the
    /// toasts that offer a comment back.
    fn is_outside(&self, position: Point<Pixels>) -> bool {
        if self.gallery.key().is_some() {
            return false;
        }
        let list = &self.comment_list;
        let on = |control: &Cell<Option<Bounds<Pixels>>>| {
            control.get().is_some_and(|it| it.contains(&position))
        };
        let on_bar = on(&list.steps) && !self.files.is_empty();
        !(list.is_open() && (on(&list.button) || on_bar || self.dropped.places().any(on)))
    }
}

#[cfg(test)]
mod tests;
