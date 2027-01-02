//! Changes to the text: typing over the selection, Enter with the line's indentation, and Undo
//! and Redo, each saving afterwards when auto-save is on. Then what has to follow the text when it
//! changes, here or anywhere else.

use std::ops::Range;

use gpui::{Context, Window};
use model::{Document, TextChange};

use super::{
    Editor, HoverHost as _,
    keys::{Newline, Redo, Undo},
    own_text::line_ending,
    saving::AUTO_SAVE_DELAY,
};
use crate::text_editing::{Selection, TextEditing};

/// Counts undoing and redoing too.
pub(super) fn revision(document: &Document) -> usize {
    document.snapshot().stamp().revision
}

impl Editor {
    /// Without a `range`, replaces the selection. Does nothing in a read-only document, or where it
    /// would reach into a conflict's marker line.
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

    pub(super) fn edit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let Some(lines) = self.text(cx) else {
            return;
        };
        let first = lines.byte_to_line(range.start);
        let removed = lines.byte_to_line(range.end) - first;
        self.shift_revealed(first, removed, text.matches('\n').count());
        let cursor = Selection::at(range.start + text.len());
        self.change_text(cursor, |document, cx| document.edit(range, text, cx), cx);
    }

    /// Makes an `edit` that leaves the selection as `selection`.
    pub(super) fn change_text(
        &mut self,
        selection: Selection,
        edit: impl FnOnce(&mut Document, &mut Context<Document>) -> Option<TextChange>,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let auto_saves = self.auto_saves(cx);
        let change = document.update(cx, |document, cx| {
            let change = edit(document, cx);
            if auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
            change
        });
        self.selection = selection;
        self.goal = None;
        if let Some(change) = change {
            self.text_changed(&change, cx);
        }
        self.reveal_cursor(cx);
    }

    /// Has everything but the rows follow a change, which [`Self::update_rows`] does. The editor's
    /// own changes come here at once, and again with the document's event, which then does nothing.
    pub(super) fn text_changed(&mut self, change: &TextChange, cx: &mut Context<Self>) {
        let edits = change.edits.iter();
        let edits: Vec<_> = edits
            .map(|edit| (edit.old.clone(), edit.new.clone()))
            .collect();
        if !self.conflicts.follow(&edits, change.after.revision) {
            return;
        }
        self.clear_hover(cx);
        self.conflicts.forget_step();
        self.panes.stop_sliding();
        self.clamp_selection(cx);
        self.find_conflicts(cx);
        self.say_settled(cx);
        self.search_text(cx);
    }

    /// Keeps the revealed lines below `first` on the same text after an edit there replaced
    /// `removed` line breaks with `added`.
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

    /// Keeps the current line's indentation and line ending.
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
