//! Changes to the text: typing over the selection, Enter with the line's indentation, and Undo
//! and Redo, each saving afterwards when auto-save is on.

use std::ops::Range;

use gpui::{Context, Window};
use model::Document;

use super::{
    Editor,
    keys::{Newline, Redo, Undo},
    own_text::line_ending,
    saving::AUTO_SAVE_DELAY,
};
use crate::text_editing::{Selection, TextEditing};

/// How many times `document`'s text has changed, undoing and redoing included.
pub(super) fn revision(document: &Document) -> usize {
    document.snapshot().stamp().revision
}

impl Editor {
    /// Replaces the selection, or the bytes in `range`, with `text`, and puts the cursor after
    /// it. Does nothing in a read-only document, or where it would reach into a conflict's
    /// marker line.
    pub(super) fn insert(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let range = self.selection.replaced(range);
        if self.editable(cx)
            && !self.reaches_marker(&range, cx)
            && !self.edit_own_text(&range, text, cx)
        {
            self.edit(range, text, cx);
        }
    }

    /// Replaces the bytes in `range` with `text` and puts the cursor after it.
    pub(super) fn edit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        self.clear_hover(cx);
        self.conflicts.forget_step();
        self.panes.stop_sliding();
        let lines = document.read(cx).text();
        let first = lines.byte_to_line(range.start);
        let removed = lines.byte_to_line(range.end) - first;
        self.shift_revealed(first, removed, text.matches('\n').count());
        let auto_saves = self.auto_saves(cx);
        document.update(cx, |document, cx| {
            document.edit(range.clone(), text, cx);
            if auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
        });
        let end = range.start + text.len();
        let revision = revision(document.read(cx));
        self.conflicts
            .follow(&[(range.clone(), range.start..end)], revision);
        self.selection = Selection::at(end);
        self.goal = None;
        self.reveal_cursor(cx);
    }

    /// Moves the revealed lines below line `first` along, after an edit there that replaced
    /// `removed` line breaks with `added`, so they stay on the same text.
    fn shift_revealed(&mut self, first: usize, removed: usize, added: usize) {
        let shift = |line: usize| {
            if line <= first {
                line
            } else {
                (line + added).saturating_sub(removed).max(first + 1)
            }
        };
        for range in &mut self.revealed {
            *range = shift(range.start)..shift(range.end);
        }
        self.revealed.retain(|range| !range.is_empty());
    }

    /// Starts a new line with the current line's indentation and line ending.
    pub(super) fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let index = text.byte_to_line(self.selection.range.start);
        let (_, line) = self.shown_line(text, index);
        let indent = &line[..line.len() - line.trim_start().len()];
        let ending = line_ending(text, index);
        self.insert(None, &format!("{ending}{indent}"), cx);
    }

    pub(super) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.history(Document::undo, window, cx);
    }

    pub(super) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.history(Document::redo, window, cx);
    }

    fn history(
        &mut self,
        step: fn(&mut Document, &mut Context<Document>) -> Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What it would change isn't in view, and could be the file coming back.
        if self.conflicts.hides_text() {
            return;
        }
        let Some(document) = self.document.clone() else {
            return;
        };
        let auto_saves = self.auto_saves(cx);
        let cursor = document.update(cx, |document, cx| {
            let cursor = step(document, cx);
            if cursor.is_some() && auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
            cursor
        });
        if let Some(cursor) = cursor {
            // Once the conflicts have followed the edit, which laying the lines out again needs.
            cx.defer_in(window, move |this, window, cx| {
                this.move_cursor(cursor, false, window, cx)
            });
        }
    }
}
