//! What Escape does: it closes one thing at a time, then leaves the page. And what a press outside a
//! form or the comments list does, which closes it.

use std::cell::Cell;

use gpui::{App, Bounds, Context, Focusable, MouseDownEvent, Pixels, Point, Window};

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

    /// For a press outside what's open over the page. The page stays where it is, since the press may
    /// be on it.
    pub(super) fn press_outside(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An image opens over them.
        if self.gallery.key().is_some() {
            return;
        }
        self.close_forms(cx);
        if self.comment_list.is_open() && !self.is_for_comments(event.position) {
            if self.focused_reply_box(window, cx).is_some() {
                window.focus(&self.focus_handle, cx);
            }
            self.close_comments(false, window, cx);
        }
    }

    /// Whether the comments list's own controls outside it are at `position`: the button that opens it,
    /// the bar that steps through it and the toasts that offer a comment back.
    fn is_for_comments(&self, position: Point<Pixels>) -> bool {
        let list = &self.comment_list;
        let on = |control: &Cell<Option<Bounds<Pixels>>>| {
            control.get().is_some_and(|it| it.contains(&position))
        };
        on(&list.button) || on(&list.steps) || self.dropped.is_held()
    }
}

#[cfg(test)]
mod tests;
