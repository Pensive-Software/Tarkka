//! Going to where a symbol in the page's code is defined, as the editor does: holding Ctrl (Cmd on
//! macOS) underlines the word under the pointer, and clicking it goes there. The page scrolls to
//! one in a file it has, and asks for any other to be opened on its own.

use std::ops::Range;

use gpui::{Context, Modifiers, ModifiersChangedEvent, Pixels, Point, Window};
use model::{DiffLine, FileKey, ReviewPlace};

use super::{ReadingEvent, ReadingView, picking::PickedBy};
use crate::editor::name_at;

/// A word whose definition a click goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    /// The row it's in.
    pub row: usize,
    /// In its file's text.
    pub word: Range<usize>,
}

impl ReadingView {
    /// Underlines the word under `position` while `modifiers` hold Ctrl, when a language server
    /// can say where it's defined. Goes by where lines were painted last frame.
    pub(super) fn update_link(
        &mut self,
        position: Point<Pixels>,
        modifiers: &Modifiers,
        cx: &mut Context<Self>,
    ) {
        let under = (modifiers.secondary(cx) && self.drag.is_none())
            .then(|| self.painted.under(position))
            .flatten();
        let link = under.and_then(|(row, offset, _)| {
            let file = self.lines.rows[row].file;
            let document = self.files[file].file.document.as_ref()?.read(cx);
            document.language_server()?;
            let word = name_at(document.text(), offset)?;
            Some(Link { row, word })
        });
        if self.link != link {
            self.link = link;
            cx.notify();
        }
    }

    pub(super) fn on_modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_link(window.mouse_position(), &event.modifiers, cx);
    }

    /// Goes to the definition of the word that's underlined, once the server says where it is.
    pub(super) fn follow_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Link { row, word }) = self.link.take() else {
            return;
        };
        let file = self.lines.rows[row].file;
        let Some(document) = self.files[file].file.document.clone() else {
            return;
        };
        let answer = document.update(cx, |document, cx| document.definition(word.start, cx));
        self.defining = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some((key, offset)) = answer.await {
                this.update_in(cx, |this, window, cx| {
                    if !this.go_to_offset(&key, offset, window, cx) {
                        cx.emit(ReadingEvent::OpenDefinition(key, offset));
                    }
                })
                .ok();
            }
        }));
        cx.notify();
    }

    /// Picks the line `offset` is on in the file `key` names and scrolls to it, opening the folds
    /// it's in. Returns whether the page has that line.
    fn go_to_offset(
        &mut self,
        key: &FileKey,
        offset: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.source().as_ref() != Some(&key.source) {
            return false;
        }
        let Some(file) = self.file_at(&key.path) else {
            return false;
        };
        let Some(document) = &self.files[file].file.document else {
            return false;
        };
        // The server's copy can differ from the one shown.
        let text = document.read(cx).text();
        let line = DiffLine::New(text.byte_to_line(offset.min(text.len_bytes())));
        if self.lines.row_of(file, line).is_none() {
            let place = ReviewPlace::Lines {
                first: line,
                last: line,
            };
            self.files[file].reveal_place(&place, cx);
            self.follow_documents(cx);
            self.lay_out();
        }
        let Some(row) = self.lines.row_of(file, line) else {
            return false;
        };
        if self.writing.is_none() {
            self.pick_row(file, row, None, PickedBy::Pointer);
        }
        let changes = self.lines.changes_in(file);
        if !changes.is_empty() {
            let above = self.lines.changes[changes.clone()]
                .partition_point(|change| change.rows.start <= row);
            self.set_current(changes.start + above.saturating_sub(1), cx);
        }
        self.pinned = true;
        self.scroll_to_definition(row, window, cx);
        cx.notify();
        true
    }

    /// Leaves a page that shows `row` already where it is, and otherwise puts it near the top, as
    /// what it defines is below it.
    fn scroll_to_definition(&mut self, row: usize, window: &Window, cx: &mut Context<Self>) {
        self.measure(window, cx);
        let Some(band) = self.band(window, cx) else {
            return;
        };
        let (top, bottom) = (self.geometry.top(row), self.geometry.bottom(row));
        if top < band.top || bottom > band.bottom {
            let landing = self.steps(window, cx).lengths.landing;
            self.glide(top - landing, window, cx);
        }
    }
}

#[cfg(test)]
mod tests;
