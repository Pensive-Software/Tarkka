//! Going to where a symbol is defined. Holding Ctrl (Cmd on macOS) underlines the word under the
//! pointer, and clicking it moves the cursor to the definition, in this file, another, or one that
//! only the language server has, such as the source of a library's class.

use std::ops::Range;

use gpui::{App, Context, EventEmitter, Modifiers, ModifiersChangedEvent, Pixels, Point, Window};
use model::{FileKey, Rope};

use super::{Editor, hover::word_at};
use crate::text_editing::{Selection, TextEditing as _};

/// Asks for another file to be shown, where a definition is. The editor puts the cursor on it
/// once it's given that file.
pub struct OpenDefinition(pub FileKey);

impl EventEmitter<OpenDefinition> for Editor {}

/// The word at the byte `offset` of `text`, when it could be a symbol's name.
pub(crate) fn name_at(text: &Rope, offset: usize) -> Option<Range<usize>> {
    let under = text.get_char(text.try_byte_to_char(offset).ok()?)?;
    (under.is_alphanumeric() || under == '_').then(|| word_at(text, offset))
}

pub(super) struct PendingDefinition {
    key: FileKey,
    offset: usize,
}

impl Editor {
    /// Underlines the word under `position` while `modifiers` hold Ctrl, when a language server
    /// can say where it's defined.
    pub(super) fn update_link(
        &mut self,
        position: Point<Pixels>,
        modifiers: &Modifiers,
        cx: &mut Context<Self>,
    ) {
        let link = self
            .document
            .as_ref()
            .filter(|document| document.read(cx).language_server().is_some())
            .filter(|_| modifiers.secondary(cx) && !self.selecting)
            .and_then(|_| self.source_under(position))
            .and_then(|offset| name_at(self.text(cx)?, offset));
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

    pub(super) fn go_to_definition(
        &mut self,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let answer = document.update(cx, |document, cx| document.definition(offset, cx));
        self.definition = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some((key, offset)) = answer.await {
                this.update_in(cx, |this, window, cx| {
                    this.show_definition(key, offset, window, cx)
                })
                .ok();
            }
        }));
    }

    /// Goes to `offset` in the file `key` names, which it asks for first when another one shows.
    pub(crate) fn show_definition(
        &mut self,
        key: FileKey,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .document
            .as_ref()
            .is_some_and(|document| *document.read(cx).key() == key)
        {
            let offset = self.clamped(offset, cx);
            self.move_cursor(offset, false, window, cx);
        } else {
            self.pending_definition = Some(PendingDefinition {
                key: key.clone(),
                offset,
            });
            cx.emit(OpenDefinition(key));
        }
    }

    /// On the definition the file was opened for, if any.
    pub(super) fn take_pending_definition(&mut self, key: &FileKey, cx: &App) -> Option<usize> {
        let pending = self.pending_definition.take()?;
        (pending.key == *key).then(|| self.clamped(pending.offset, cx))
    }

    /// Moves `offset` into the text and onto a character boundary, since the server's copy of the
    /// file can differ from the one shown.
    fn clamped(&self, offset: usize, cx: &App) -> usize {
        let mut selection = Selection::at(offset);
        if let Some(text) = self.text(cx) {
            selection.clamp(text);
        }
        selection.cursor()
    }
}
