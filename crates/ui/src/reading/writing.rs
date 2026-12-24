//! Writing a comment under the lines it's on, which can still change while it's written.

use std::{ops::RangeInclusive, path::PathBuf};

use components::{CommentBox, height_at};
use gpui::{AnyElement, App, Context, Entity, Focusable, Pixels, Window, div, prelude::*};
use model::{DiffLine, ReviewPlace};

use super::{
    AddComment, Dismiss, ReadingView, TakeLineAbove, TakeLineBelow, WRITING, WriteComment,
    comments::{Code, Comment, CommentId},
    dropped::What,
    follow::Followed,
    lines::{RowKind, Under},
    picking::{Pick, PickedBy},
    snippet::numbers,
};
use crate::{shortcut::shortcut, text_input::TextInput, view_callback};

pub(super) struct Writing {
    input: Entity<TextInput>,
    /// The lines it's on, which stay when others are picked.
    pick: Pick,
    /// The comment being changed, which comes back if this is canceled.
    was: Option<Comment>,
    /// Whether the next frame scrolls to show all of it.
    follow: bool,
    /// How tall the box is, once it's been measured.
    height: Pixels,
}

/// What a comment being written would be.
pub(super) struct Draft {
    text: String,
    path: PathBuf,
    lines: (DiffLine, DiffLine),
    code: Option<Code>,
}

impl Writing {
    pub fn pick(&self) -> Pick {
        self.pick
    }

    pub fn height(&self) -> Pixels {
        self.height
    }

    /// Whether closing it would lose something: what's typed, or the comment being changed.
    pub fn has_unsent(&self, cx: &App) -> bool {
        self.was.is_some() || !self.input.read(cx).text().trim().is_empty()
    }

    pub fn was_mut(&mut self) -> Option<&mut Comment> {
        self.was.as_mut()
    }
}

impl ReadingView {
    pub(super) fn write_comment(
        &mut self,
        _: &WriteComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.comment_list.is_open() {
            return;
        }
        if let Some(writing) = &self.writing {
            // Back to the one that's started.
            return self.move_writing(writing.pick, window, cx);
        }
        if let Some(pick) = self.pick.filter(|pick| self.pick_rows(*pick).is_some()) {
            self.start_writing(pick, String::new(), None, window, cx);
        }
    }

    pub(super) fn start_writing(
        &mut self,
        pick: Pick,
        text: String,
        was: Option<Comment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::area(CommentBox::ROWS..=CommentBox::ROWS, cx);
            input.set_text(text, cx);
            input
        });
        self.writing = Some(Writing {
            input,
            pick,
            was,
            follow: true,
            height: Pixels::ZERO,
        });
        self.move_writing(pick, window, cx);
    }

    #[cfg(any(test, feature = "mocks"))]
    pub(super) fn type_comment(&mut self, text: &'static str, cx: &mut Context<Self>) {
        if let Some(writing) = &self.writing {
            writing
                .input
                .update(cx, |input, cx| input.set_text(text, cx));
        }
    }

    /// What's typed in the box, and the lines it's on.
    #[cfg(test)]
    pub(super) fn written(&self, cx: &App) -> Option<(String, (DiffLine, DiffLine))> {
        let writing = self.writing.as_ref()?;
        let text = writing.input.read(cx).text().to_string();
        Some((text, self.pick_lines(writing.pick)?))
    }

    /// Puts the box under the lines of `pick`, ready to type in.
    pub(super) fn move_writing(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        self.pick = Some(pick);
        writing.pick = pick;
        writing.follow = true;
        let one = pick.from == pick.to;
        writing.input.update(cx, |input, cx| {
            let placeholder = match one {
                true => "Comment on this line",
                false => "Comment on these lines",
            };
            input.set_placeholder(placeholder, cx);
        });
        window.focus(&writing.input.focus_handle(cx), cx);
        self.pinned = true;
        self.lay_out();
        cx.notify();
    }

    /// Scrolls to show the whole box once it's been laid out.
    pub(super) fn follow_writing(&mut self, window: &Window, cx: &mut Context<Self>) {
        let writing = self.writing.as_mut().filter(|_| self.measured.is_some());
        if !writing.is_some_and(|writing| std::mem::take(&mut writing.follow)) {
            return;
        }
        let row = |kind| self.lines.rows.iter().position(|row| row.kind == kind);
        let (Some(row), Some(band)) = (row(RowKind::Writing), self.band(window, cx)) else {
            return;
        };
        if self.geometry.bottom(row) > band.bottom || self.geometry.top(row) < band.top {
            self.scroll_to_row(row, window, cx);
        }
    }

    pub(super) fn add_comment(
        &mut self,
        _: &AddComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(writing) = &self.writing else {
            return;
        };
        let text = writing.input.read(cx).text().trim().to_string();
        let pick = writing.pick;
        let Some(lines) = self.pick_lines(pick).filter(|_| !text.is_empty()) else {
            return;
        };
        self.writing = None;
        let path = self.files[pick.file].file.change.path.clone();
        let code = self.code(pick.file, lines);
        self.comments.write(pick.file, path, lines, code, text);
        self.leave_writing(pick, window, cx);
    }

    pub(super) fn cancel_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let pick = writing.pick;
        let text = writing.input.read(cx).text().to_string();
        let edits = writing.was.as_ref().map(|was| was.id);
        let same = writing
            .was
            .as_ref()
            .is_some_and(|was| was.text() == text.trim() && was.lines() == self.pick_lines(pick));
        if !text.trim().is_empty() && !same {
            self.offer_back(What::Draft { pick, text, edits }, pick, cx);
        }
        if let Some(was) = writing.was {
            self.comments.restore(was);
        }
        self.leave_writing(pick, window, cx);
    }

    /// What's been typed, with the lines it's on, for [`Self::keep_draft`].
    pub(super) fn draft(&self, cx: &App) -> Option<Draft> {
        let writing = self.writing.as_ref()?;
        let pick = writing.pick;
        let lines = self.pick_lines(pick)?;
        Some(Draft {
            text: writing.input.read(cx).text().trim().to_string(),
            path: self.files[pick.file].file.change.path.clone(),
            lines,
            code: self.code(pick.file, lines),
        })
    }

    /// Moves the box with its lines. When its file went or has none to show, `draft` becomes a
    /// comment instead, so nothing typed is lost.
    pub(super) fn keep_draft(&mut self, draft: Option<Draft>, followed: &Followed, cx: &App) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        let file = writing.pick.file;
        if let Some(now) = followed.place(file)
            && let Some(moves) = followed.moves(now)
            && let Ok(line) = moves.follow(writing.pick.to)
            && let line = self.files[now].now(line, cx)
            && let Some(near) = self.files[now].nearest(line, cx)
            && near != line
        {
            let place = ReviewPlace::Lines {
                first: line,
                last: line,
            };
            self.files[now].reveal_place(&place, cx);
        }
        if let Some(pick) = followed.pick(writing.pick, &self.files, cx) {
            writing.pick = pick;
            return;
        }
        self.put_away = Some(writing.input.focus_handle(cx));
        let was = self.writing.take().and_then(|writing| writing.was);
        match draft.filter(|draft| !draft.text.is_empty()) {
            Some(it) => {
                (self.comments).write(file, it.path, it.lines, it.code, it.text);
            }
            None => {
                if let Some(was) = was {
                    self.comments.restore(was);
                }
            }
        }
    }

    /// Goes back to the page, on the last of the lines that were written on.
    fn leave_writing(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, last)) = self.pick_lines(pick) {
            self.pick = Some(Pick {
                file: pick.file,
                from: last,
                to: last,
            });
            self.picked_by = PickedBy::Page;
        }
        self.lay_out();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn edit_comment(
        &mut self,
        id: CommentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing.is_some() {
            return;
        }
        let place = self
            .comments
            .get(id)
            .and_then(|comment| comment.file.zip(comment.lines()));
        let Some((file, (from, to))) = place else {
            return;
        };
        let Some(comment) = self.comments.remove(id) else {
            return;
        };
        let text = comment.text();
        let pick = Pick { file, from, to };
        self.start_writing(pick, text, Some(comment), window, cx);
    }

    pub(super) fn take_line_above(
        &mut self,
        _: &TakeLineAbove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_line(false, window, cx);
    }

    pub(super) fn take_line_below(
        &mut self,
        _: &TakeLineBelow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_line(true, window, cx);
    }

    /// Takes the next line of the file above or below into the comment too.
    fn take_line(&mut self, below: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self.writing.as_ref().map(|writing| writing.pick) else {
            return;
        };
        let Some((rows, (first, last))) = self.pick_rows(pick).zip(self.pick_lines(pick)) else {
            return;
        };
        let file = pick.file;
        let all = self.lines.rows_of(file);
        let line = |row: usize| self.lines.rows[row].line();
        let (from, to) = match below {
            true => (Some(first), (rows.end() + 1..all.end).find_map(line)),
            false => ((all.start..*rows.start()).rev().find_map(line), Some(last)),
        };
        if let (Some(from), Some(to)) = (from, to) {
            self.move_writing(Pick { file, from, to }, window, cx);
        }
    }

    /// The rows of the lines the comment being written is on.
    pub(super) fn written_rows(&self) -> Option<RangeInclusive<usize>> {
        self.pick_rows(self.writing.as_ref()?.pick)
    }

    /// The row the box goes in, under the last of its lines.
    pub(super) fn writing_row(&self) -> Option<Under> {
        let pick = self.writing.as_ref()?.pick;
        let (_, line) = self.pick_lines(pick)?;
        Some(Under {
            file: pick.file,
            line,
            kind: RowKind::Writing,
        })
    }

    /// Works out how tall the box is, which its lines and the page's width change, and has the page
    /// measured with it. Only for while the page draws.
    pub(super) fn measure_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.writing_box(window, cx) else {
            return;
        };
        let width = self.bounds.get().unwrap_or_default().size.width;
        let height = height_at(width, form, window, cx);
        if let Some(writing) = &mut self.writing
            && writing.height != height
        {
            writing.height = height;
            self.measured = None;
        }
    }

    pub(super) fn writing_box(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let writing = self.writing.as_ref()?;
        let width = self.bounds.get()?.size.width;
        let rows = self.written_rows()?;
        let picked = rows
            .clone()
            .filter(|&row| self.lines.rows[row].line().is_some());
        let lines = match (picked.count(), numbers(&self.lines, rows)) {
            (1, Some(number)) => format!("Line {number}"),
            (1, None) => "Removed line".into(),
            (count, Some(numbers)) => format!("{count} lines, {numbers}"),
            (count, None) => format!("{count} removed lines"),
        };
        let input = writing.input.clone();
        let focused = input.focus_handle(cx).is_focused(window);
        let form = CommentBox::new(lines, input, width)
            .focused(focused)
            .keys(shortcut(&Dismiss, cx), shortcut(&AddComment, cx))
            .on_grow(
                view_callback(cx, |this: &mut Self, window, cx| {
                    this.take_line(false, window, cx)
                }),
                view_callback(cx, |this: &mut Self, window, cx| {
                    this.take_line(true, window, cx)
                }),
            )
            .on_cancel(view_callback(cx, Self::cancel_writing))
            .on_add(view_callback(cx, |this: &mut Self, window, cx| {
                this.add_comment(&AddComment, window, cx)
            }));
        let form = div()
            .key_context(WRITING)
            .on_action(cx.listener(Self::add_comment))
            .on_action(cx.listener(Self::take_line_above))
            .on_action(cx.listener(Self::take_line_below))
            .child(form);
        Some(form.into_any_element())
    }
}
