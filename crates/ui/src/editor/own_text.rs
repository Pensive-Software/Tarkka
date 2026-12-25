//! Text of the user's own in the result of a conflict that waits for its answers. It's kept on
//! whole lines right over the conflict's, so it stays when the conflict is settled, and until
//! there's any, an empty line shows there to type it on.

use std::ops::Range;

use gpui::{App, Context};
use model::Rope;

use super::{Editor, conflicts::Conflicts};
use crate::text_editing::{Selection, movement};

/// The line break `line` of `text` ends with, or would.
pub(super) fn line_ending(text: &Rope, line: usize) -> &'static str {
    match text.line(line).to_string().ends_with("\r\n") {
        true => "\r\n",
        false => "\n",
    }
}

impl Conflicts {
    /// The conflict that shows an empty line to type on in place of `line`, its first.
    pub(super) fn blank_on(&self, line: usize) -> Option<usize> {
        let framed = self.framed();
        framed
            .iter()
            .position(|it| it.blank && it.lines.start == line)
    }

    /// The conflict whose result `line` shows in.
    pub(super) fn result_with(&self, line: usize) -> Option<usize> {
        let framed = self.framed();
        let result = framed.iter().position(|it| it.result.contains(&line));
        result.or_else(|| self.blank_on(line))
    }
}

impl Editor {
    /// Whether any conflict that shows has text of the user's own in its result.
    pub fn has_own_text(&self) -> bool {
        let mut framed = self.conflicts.framed().iter();
        framed.any(|framed| framed.own_lines() > 0)
    }

    /// Line `line` of `text` without its line ending, and the byte it starts at, as it shows. The
    /// one an empty result shows to type on is a conflict's marker line in the text.
    pub(super) fn shown_line(&self, text: &Rope, line: usize) -> (usize, String) {
        match self.conflicts.blank_on(line) {
            Some(_) => (text.line_to_byte(line), String::new()),
            None => movement::line(text, line),
        }
    }

    /// Whether the cursor sits on the line an empty result shows to type on.
    pub(super) fn on_blank(&self, cx: &App) -> bool {
        self.text(cx).is_some_and(|text| {
            let line = text.byte_to_line(self.selection.cursor());
            self.conflicts.blank_on(line).is_some()
        })
    }

    /// Where the cursor goes for `offset`. From an empty result's line, anywhere further along the
    /// marker line it stands in for is past the conflict.
    pub(super) fn past_blank(&self, offset: usize, cx: &App) -> usize {
        let Some(text) = self.text(cx).filter(|_| self.on_blank(cx)) else {
            return offset;
        };
        let cursor = self.selection.cursor();
        let line = text.byte_to_line(cursor);
        match offset > cursor && text.byte_to_line(offset) == line {
            true => text.line_to_byte(line + 1),
            false => offset,
        }
    }

    /// Marks the conflict whose result the cursor is in, where one is marked.
    pub(super) fn mark_typed_in(&mut self, cx: &App) {
        let line = (self.text(cx)).map(|text| text.byte_to_line(self.selection.cursor()));
        let conflict = line.and_then(|line| self.conflicts.result_with(line));
        self.mark_conflict(conflict);
    }

    /// Replaces the bytes in `range` with `text` where that starts or ends the user's own text over
    /// a conflict, keeping that on whole lines. False for any other edit.
    pub(super) fn edit_own_text(
        &mut self,
        range: &Range<usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(rope) = self.text(cx).cloned() else {
            return false;
        };
        let line = rope.byte_to_line(range.end);
        if let Some(conflict) = self.conflicts.blank_on(line) {
            return self.edit_at_blank(conflict, range, text, &rope, cx);
        }
        let own = self.conflicts.framed().iter().find(|framed| {
            framed.landed.is_none() && framed.own_lines() > 0 && framed.result.end == line + 1
        });
        let empties = own.is_some_and(|framed| {
            text.is_empty()
                && range.start == rope.line_to_byte(framed.result.start)
                && range.end == movement::end(&rope, range.end)
        });
        if empties {
            // Its last line goes too, which leaves the empty one to type on.
            self.edit(range.start..rope.line_to_byte(line + 1), "", cx);
        }
        empties
    }

    /// Replaces `range`, which ends at the empty line of the `conflict`th that shows.
    fn edit_at_blank(
        &mut self,
        conflict: usize,
        range: &Range<usize>,
        text: &str,
        rope: &Rope,
        cx: &mut Context<Self>,
    ) -> bool {
        if range.is_empty() {
            if !text.is_empty() && self.conflicts.slot(conflict, rope).is_some() {
                let ending = line_ending(rope, rope.byte_to_line(range.end));
                self.edit(range.clone(), ending, cx);
                self.edit(range.clone(), text, cx);
            }
            return true;
        }
        let above = movement::line(rope, rope.byte_to_line(range.start)).0;
        if range.start == above && text.is_empty() {
            return false;
        }
        // The line break before it stays, so nothing joins the conflict's first line.
        let range = range.start..movement::previous(rope, range.end);
        if range.is_empty() && text.is_empty() {
            self.selection = Selection::at(range.start);
            self.cursor_moved(cx);
        } else {
            self.edit(range, text, cx);
        }
        true
    }
}
