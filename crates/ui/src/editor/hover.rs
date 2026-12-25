//! The card that shows once the pointer rests on text: the problems there, and what the
//! language server says about the symbol.

use std::{ops::Range, time::Duration};

use components::{HoverCard, Tone};
use gpui::{App, AppContext, Context, Pixels, Task};
use markdown::Document;
use model::{DiagnosticSeverity, Rope};

use super::Editor;
use crate::{text_editing::movement, written::Written};

pub(super) const HOVER_DELAY: Duration = Duration::from_millis(450);
/// Gives the pointer time to reach the card.
const LEAVE_DELAY: Duration = Duration::from_millis(250);

pub(super) struct HoverState {
    /// The byte under the pointer.
    pub offset: usize,
    /// Of the text that `offset` is in.
    revision: usize,
    pub line: usize,
    /// From the editor's left edge.
    pub x: Pixels,
    /// Which of its line's rows the card hangs below.
    pub row: usize,
    /// What the pointer can move over without starting again: the word, or the server's symbol.
    pub range: Range<usize>,
    /// Set once the pointer has rested long enough.
    pub shown: bool,
    /// From the language server.
    pub info: Option<Written>,
    _task: Task<()>,
    /// Closes the card unless the pointer reaches it first.
    leaving: Option<Task<()>>,
}

impl Editor {
    /// Shows the card at once. `x` is its left edge, from the editor's.
    #[cfg(any(test, feature = "mocks"))]
    pub fn hover(&mut self, offset: usize, x: Pixels, cx: &mut Context<Self>) {
        self.hover_offset(offset, x, 0, Duration::ZERO, cx);
    }

    /// `x` is the card's left edge from the editor's, and `row` the row of the line that the text
    /// is on.
    pub(super) fn hover_offset(
        &mut self,
        offset: usize,
        x: Pixels,
        row: usize,
        delay: Duration,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let document_now = document.read(cx);
        let text = document_now.text();
        // Where lines were painted can be from before the text changed.
        if offset > text.len_bytes() || text.char_to_byte(text.byte_to_char(offset)) != offset {
            return;
        }
        let revision = document_now.snapshot().stamp().revision;
        let line = text.byte_to_line(offset);
        let range = word_at(text, offset);
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let Ok(request) = this.update(cx, |this, cx| {
                if let Some(hover) = &mut this.hover {
                    hover.shown = true;
                }
                cx.notify();
                document.update(cx, |document, cx| document.hover(offset, cx))
            }) else {
                return;
            };
            let Some(info) = request.await else {
                return;
            };
            let written = Written::new(Document::docs(&info.markdown));
            let coloring = written.coloring(None);
            let shown = this.update(cx, |this, cx| {
                if let Some(hover) = &mut this.hover {
                    hover.range = info.range.unwrap_or(hover.range.clone());
                    hover.info = Some(written);
                    cx.notify();
                }
            });
            let Some(coloring) = coloring.filter(|_| shown.is_ok()) else {
                return;
            };
            let look = cx.background_spawn(async move { coloring() }).await;
            this.update(cx, |this, cx| {
                if let Some(info) = this.hover.as_mut().and_then(|hover| hover.info.as_mut()) {
                    info.look = look.into();
                    cx.notify();
                }
            })
            .ok();
        });
        // Replacing the hover drops its task, so an older answer can't land on it.
        self.hover = Some(HoverState {
            offset,
            revision,
            line,
            x,
            row,
            range,
            shown: false,
            info: None,
            _task: task,
            leaving: None,
        });
    }

    /// The card stays while the pointer is on the same word or symbol.
    pub(super) fn keep_hover(&mut self, offset: usize) -> bool {
        let Some(hover) = self
            .hover
            .as_mut()
            .filter(|hover| hover.range.contains(&offset))
        else {
            return false;
        };
        hover.leaving = None;
        true
    }

    /// The pointer may be on its way to the card.
    pub(super) fn leave_text(&mut self, cx: &mut Context<Self>) {
        let Some(hover) = self.hover.as_mut().filter(|hover| hover.shown) else {
            self.clear_hover(cx);
            return;
        };
        hover.leaving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            this.update(cx, |this, cx| this.clear_hover(cx)).ok();
        }));
    }

    /// The card stays while the pointer is on it.
    pub(super) fn hover_card_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if let Some(hover) = &mut self.hover {
                hover.leaving = None;
            }
        } else {
            self.clear_hover(cx);
        }
    }

    /// Closes the card, as when the file reloads.
    pub(super) fn follow_text_under_hover(&mut self, cx: &mut Context<Self>) {
        let revision = self
            .document
            .as_ref()
            .map(|document| document.read(cx).snapshot().stamp().revision);
        if self
            .hover
            .as_ref()
            .is_some_and(|hover| Some(hover.revision) != revision)
        {
            self.clear_hover(cx);
        }
    }

    pub(super) fn clear_hover(&mut self, cx: &mut Context<Self>) {
        if self.hover.take().is_some_and(|hover| hover.shown) {
            cx.notify();
        }
    }

    /// `None` when the hover isn't on `line` or has nothing to say. Returns the card's left edge
    /// and the row it hangs below too.
    pub(super) fn hover_card(&self, line: usize, cx: &App) -> Option<(Pixels, usize, HoverCard)> {
        let hover = self
            .hover
            .as_ref()
            .filter(|hover| hover.shown && hover.line == line)?;
        let document = self.document.as_ref()?.read(cx);
        let mut card = HoverCard::new("hover");
        for diagnostic in document
            .diagnostics()
            .iter()
            .filter(|diagnostic| covers(&diagnostic.range, hover.offset))
        {
            let tone = match diagnostic.severity {
                DiagnosticSeverity::Error => Tone::Error,
                DiagnosticSeverity::Warning => Tone::Warning,
                DiagnosticSeverity::Information | DiagnosticSeverity::Hint => Tone::Neutral,
            };
            card = card.problem(
                tone,
                diagnostic.message.clone(),
                diagnostic.source.clone().map(Into::into),
            );
        }
        if let Some(info) = &hover.info {
            card = card.docs(info.document.clone(), info.look.clone());
        }
        (!card.is_empty()).then_some((hover.x, hover.row, card))
    }
}

/// A problem with no width covers the character after it, where it's drawn.
pub(super) fn covers(range: &Range<usize>, offset: usize) -> bool {
    range.start <= offset && offset < range.end.max(range.start + 1)
}

/// The character at `offset` when it isn't in a word.
pub(super) fn word_at(text: &Rope, offset: usize) -> Range<usize> {
    let index = text.byte_to_line(offset);
    let (start, line) = movement::line(text, index);
    let at = offset - start;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    match line[at..].chars().next() {
        Some(c) if word(c) => {}
        under => return offset..offset + under.map_or(0, char::len_utf8),
    }
    let before = line[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| word(c))
        .last()
        .map_or(at, |(i, _)| i);
    let after = line[at..]
        .char_indices()
        .find(|&(_, c)| !word(c))
        .map_or(line.len(), |(i, _)| at + i);
    start + before..start + after
}

#[cfg(test)]
mod tests;
