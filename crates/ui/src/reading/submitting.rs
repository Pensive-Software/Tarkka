//! What the key that goes ahead does: it answers the dialog that's open, or sends the form.

use gpui::{Context, Window};

use super::{ReadingView, Submit};

impl ReadingView {
    pub(super) fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.key().is_some() {
            // It's over the form.
        } else if let Some(change) = self.asks_to() {
            self.go_ahead(change, window, cx);
        } else if self.is_reviewing() {
            self.send_review(cx);
        } else if self.is_merge_open() {
            self.merge(cx);
        } else {
            cx.propagate();
        }
    }
}
