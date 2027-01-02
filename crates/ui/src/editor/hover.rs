//! The card that shows once the pointer rests on text: the problems there, and what the
//! language server says about the symbol. The editor shows it, and so does a page of many
//! documents.

use std::{ops::Range, time::Duration};

use components::{HoverCard, Tone};
use gpui::{AnyElement, App, AppContext, Context, Entity, Pixels, Task, WeakEntity, Window};
use model::{DiagnosticSeverity, Document, Rope};

use super::{Editor, render::hang};
use crate::{text_editing::movement, written::Written};

pub(crate) const HOVER_DELAY: Duration = Duration::from_millis(450);
/// Gives the pointer time to reach the card.
pub(crate) const LEAVE_DELAY: Duration = Duration::from_millis(250);

/// What the pointer came onto.
pub(crate) struct Pointed {
    pub document: Entity<Document>,
    /// The byte under the pointer.
    pub offset: usize,
    /// The line it's on, or the row in a page of many documents.
    pub line: usize,
    /// The card's left edge, from that of what draws the line.
    pub x: Pixels,
    /// Which of its line's rows the card hangs below.
    pub row: usize,
}

pub(crate) struct HoverState {
    pub at: Pointed,
    /// What the pointer can move over without starting again: the word, or the server's symbol.
    pub range: Range<usize>,
    /// Set once the pointer has rested long enough.
    pub shown: bool,
    /// From the language server.
    pub info: Option<Written>,
    _task: Task<()>,
    /// Whether the pointer is on the card.
    on_card: bool,
    /// Closes the card unless the pointer reaches it first.
    leaving: Option<Task<()>>,
}

/// A view that shows the card of the text under the pointer, drawn with [`hang_hover`].
pub(crate) trait HoverHost: Sized + 'static {
    fn hover_state(&mut self) -> &mut Option<HoverState>;

    /// Shows the card after `delay`, unless the pointer leaves first.
    fn hover_on(&mut self, at: Pointed, delay: Duration, cx: &mut Context<Self>) {
        let (document, offset) = (at.document.clone(), at.offset);
        let text = document.read(cx).text();
        // Where lines were painted can be from before the text changed.
        if offset > text.len_bytes() || text.char_to_byte(text.byte_to_char(offset)) != offset {
            return;
        }
        let range = word_at(text, offset);
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let Ok(request) = this.update(cx, |this, cx| {
                if let Some(hover) = this.hover_state() {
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
            let written = Written::new(markdown::Document::docs(&info.markdown));
            let coloring = written.coloring(None);
            let shown = this.update(cx, |this, cx| {
                if let Some(hover) = this.hover_state() {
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
                let hover = this.hover_state().as_mut();
                if let Some(info) = hover.and_then(|hover| hover.info.as_mut()) {
                    info.look = look.into();
                    cx.notify();
                }
            })
            .ok();
        });
        // Replacing the hover drops its task, so an older answer can't land on it.
        *self.hover_state() = Some(HoverState {
            at,
            range,
            shown: false,
            info: None,
            _task: task,
            on_card: false,
            leaving: None,
        });
    }

    /// The card stays while the pointer is on the same word or symbol.
    fn keep_hover(&mut self, document: &Entity<Document>, offset: usize) -> bool {
        let hover = self.hover_state().as_mut();
        let same = |hover: &&mut HoverState| {
            hover.at.document == *document && hover.range.contains(&offset)
        };
        let Some(hover) = hover.filter(same) else {
            return false;
        };
        hover.leaving = None;
        true
    }

    /// The pointer may be on its way to the card.
    fn leave_text(&mut self, cx: &mut Context<Self>) {
        let Some(hover) = self.hover_state().as_mut().filter(|hover| hover.shown) else {
            self.clear_hover(cx);
            return;
        };
        // The card can say that the pointer is on it before the text says that it left.
        if hover.on_card {
            return;
        }
        hover.leaving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            this.update(cx, |this, cx| this.clear_hover(cx)).ok();
        }));
    }

    /// The card stays while the pointer is on it.
    fn hover_card_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if let Some(hover) = self.hover_state() {
                hover.on_card = true;
                hover.leaving = None;
            }
        } else {
            self.clear_hover(cx);
        }
    }

    fn clear_hover(&mut self, cx: &mut Context<Self>) {
        if self.hover_state().take().is_some_and(|hover| hover.shown) {
            cx.notify();
        }
    }
}

impl HoverState {
    /// `None` while it has nothing to say.
    pub fn card(&self, cx: &App) -> Option<HoverCard> {
        if !self.shown {
            return None;
        }
        let mut card = HoverCard::new("hover");
        for diagnostic in (self.at.document.read(cx).diagnostics().iter())
            .filter(|diagnostic| covers(&diagnostic.range, self.at.offset))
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
        if let Some(info) = &self.info {
            card = card.docs(info.document.clone(), info.look.clone());
        }
        (!card.is_empty()).then_some(card)
    }
}

/// `element`, which draws `line`, with the card of `hover` below the text it's for if that's on it.
pub(crate) fn hang_hover<V: HoverHost>(
    element: AnyElement,
    line: usize,
    hover: Option<&HoverState>,
    line_height: Pixels,
    host: WeakEntity<V>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let hover = hover.filter(|hover| hover.at.line == line);
    let Some((hover, card)) = hover.and_then(|hover| Some((hover, hover.card(cx)?))) else {
        return element;
    };
    // Right below the row it's on, so the pointer reaches it without crossing other text, from
    // where it rests.
    let top = line_height * (hover.at.row + 1) as f32;
    let on_hover = move |hovered, cx: &mut App| {
        host.update(cx, |view, cx| view.hover_card_hovered(hovered, cx))
            .ok();
    };
    hang(element, card, (hover.at.x, top.into()), on_hover, window)
}

impl HoverHost for Editor {
    fn hover_state(&mut self) -> &mut Option<HoverState> {
        &mut self.hover
    }
}

impl Editor {
    /// Shows the card at once. `x` is its left edge, from its line's.
    #[cfg(any(test, feature = "mocks"))]
    pub fn hover(&mut self, offset: usize, x: Pixels, cx: &mut Context<Self>) {
        self.hover_offset(offset, x, 0, Duration::ZERO, cx);
    }

    /// `x` is the card's left edge from its line's, and `row` the row of the line that the text is
    /// on.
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
        let text = document.read(cx).text();
        let line = text.byte_to_line(offset.min(text.len_bytes()));
        let at = Pointed {
            document,
            offset,
            line,
            x,
            row,
        };
        self.hover_on(at, delay, cx);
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
