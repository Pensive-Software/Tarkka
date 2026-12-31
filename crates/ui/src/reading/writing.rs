//! Writing a comment under the lines it's on, which can still change while it's written.

use std::{ops::RangeInclusive, path::PathBuf};

use components::{CommentBox, height_at};
use gpui::{AnyElement, App, Context, Entity, Focusable, Pixels, Window, div, prelude::*};
use model::{ReviewPlace, UnsentComment};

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

/// What a comment is being written on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Lines(Pick),
    /// All of this file.
    File(usize),
}

impl Target {
    pub fn file(self) -> usize {
        match self {
            Self::Lines(pick) => pick.file,
            Self::File(file) => file,
        }
    }

    /// `None` on a whole file.
    pub fn pick(self) -> Option<Pick> {
        match self {
            Self::Lines(pick) => Some(pick),
            Self::File(_) => None,
        }
    }
}

pub(super) struct Writing {
    pub input: Entity<TextInput>,
    /// Its lines stay when others are picked.
    target: Target,
    /// The comment being changed, which comes back if this is canceled.
    was: Option<Comment>,
    /// Whether the next frame scrolls to show all of it.
    follow: bool,
    /// How tall the box is, once it's been measured.
    height: Pixels,
    /// How far under the top of the box its text starts.
    field: Pixels,
    /// Whether it had the keyboard since the page opened.
    visited: bool,
}

/// What a comment being written would be.
pub(super) struct Draft {
    /// Without the space around it.
    pub text: String,
    pub path: PathBuf,
    pub place: ReviewPlace,
    /// The lines it's on. `None` on a whole file.
    pub code: Option<Code>,
    /// Whether the forge only takes it on the whole file.
    pub is_far: bool,
}

impl Writing {
    pub fn target(&self) -> Target {
        self.target
    }

    pub fn height(&self) -> Pixels {
        self.height
    }

    /// Whether closing it would lose something: what's typed, or the comment being changed.
    pub fn has_unsent(&self, cx: &App) -> bool {
        self.was.is_some() || !self.input.read(cx).text().trim().is_empty()
    }

    /// The comment being changed.
    pub fn was(&self) -> Option<&Comment> {
        self.was.as_ref()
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
            return self.move_writing(writing.target, window, cx);
        }
        if let Some(pick) = self.pick.filter(|pick| self.pick_rows(*pick).is_some()) {
            self.start_writing(Target::Lines(pick), String::new(), None, window, cx);
        }
    }

    pub(super) fn start_writing(
        &mut self,
        target: Target,
        text: String,
        was: Option<Comment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_box(target, text, was, cx);
        self.move_writing(target, window, cx);
    }

    /// Leaves the page and the keyboard where they are.
    pub(super) fn open_box(
        &mut self,
        target: Target,
        text: String,
        was: Option<Comment>,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::area(CommentBox::ROWS..=CommentBox::ROWS, cx);
            input.set_text(text, cx);
            input
        });
        self.writing = Some(Writing {
            input,
            target,
            was,
            follow: false,
            height: Pixels::ZERO,
            field: Pixels::ZERO,
            visited: false,
        });
    }

    /// Whether Escape closes the box. It leaves alone one that was still open when the page closed
    /// before, until someone goes to it.
    pub(super) fn escape_cancels_writing(&self) -> bool {
        self.writing.as_ref().is_some_and(|writing| writing.visited)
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
    pub(super) fn written(&self, cx: &App) -> Option<(String, (model::DiffLine, model::DiffLine))> {
        let writing = self.writing.as_ref()?;
        let text = writing.input.read(cx).text().to_string();
        Some((text, self.pick_lines(writing.target.pick()?)?))
    }

    /// Puts the box under what it's on, ready to type in.
    pub(super) fn move_writing(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_list_over_page(window, cx);
        self.close_forms(cx);
        let Some(writing) = &mut self.writing else {
            return;
        };
        self.pick = target.pick().or(self.pick);
        writing.target = target;
        writing.follow = true;
        writing.visited = true;
        writing.input.update(cx, |input, cx| {
            let placeholder = match target {
                Target::Lines(pick) if pick.from == pick.to => "Comment on this line",
                Target::Lines(_) => "Comment on these lines",
                Target::File(_) => "Comment on this file",
            };
            input.set_placeholder(placeholder, cx);
        });
        window.focus(&writing.input.focus_handle(cx), cx);
        self.pinned = true;
        self.lay_out();
        cx.notify();
    }

    /// Scrolls to show the whole box once it's been laid out, or from its text on where there's no
    /// room for all of it.
    pub(super) fn follow_writing(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mut writing = self.writing.as_mut().filter(|_| self.measured.is_some());
        let Some(writing) = writing.take_if(|writing| std::mem::take(&mut writing.follow)) else {
            return;
        };
        let field = writing.field;
        let row = |kind| self.lines.rows.iter().position(|row| row.kind == kind);
        let (Some(row), Some(band)) = (row(RowKind::Writing), self.band(window, cx)) else {
            return;
        };
        let (top, bottom) = (self.geometry.top(row), self.geometry.bottom(row));
        let (above, room) = (band.top - band.scroll, band.bottom - band.top);
        if bottom - top > room {
            self.glide((bottom - room).min(top + field) - above, window, cx);
        } else if bottom > band.bottom || top < band.top {
            self.scroll_to_row(row, window, cx);
        }
    }

    pub(super) fn add_comment(
        &mut self,
        _: &AddComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.writing.as_ref().map(Writing::target) else {
            return;
        };
        let draft = self.draft(cx).filter(|draft| !draft.text.is_empty());
        if draft.is_some() {
            self.end_writing(draft, cx);
            self.leave_writing(target, window, cx);
        }
    }

    pub(super) fn cancel_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let target = writing.target;
        let text = writing.input.read(cx).text().to_string();
        let edits = writing.was.as_ref().map(|was| was.id);
        let place = self.place_of(target);
        let same = writing.was.as_ref().is_some_and(|was| {
            was.text() == text.trim() && Some(&was.thread.place) == place.as_ref()
        });
        if !text.trim().is_empty() && !same {
            let draft = What::Draft {
                target,
                text,
                edits,
            };
            self.offer_back(draft, target, cx);
        }
        if let Some(was) = writing.was {
            self.comments.restore(was);
            self.show_pending(cx);
        }
        self.leave_writing(target, window, cx);
    }

    fn place_of(&self, target: Target) -> Option<ReviewPlace> {
        let Target::Lines(pick) = target else {
            return Some(ReviewPlace::File);
        };
        let (first, last) = self.pick_lines(pick)?;
        Some(ReviewPlace::Lines { first, last })
    }

    /// What's been typed, with what it's on.
    pub(super) fn draft(&self, cx: &App) -> Option<Draft> {
        let writing = self.writing.as_ref()?;
        let target = writing.target;
        let lines = target.pick().and_then(|pick| self.pick_lines(pick));
        Some(Draft {
            text: writing.input.read(cx).text().trim().to_string(),
            path: self.files[target.file()].file.change.path.clone(),
            place: self.place_of(target)?,
            code: lines.and_then(|lines| self.code(target.file(), lines)),
            is_far: target.pick().is_some_and(|pick| self.is_far(pick, cx)),
        })
    }

    /// Moves the box along with the lines it's on. When its file is gone, or has no lines to show, the
    /// box closes without losing what was typed. On uncommitted work and commits, `draft` becomes a
    /// comment. On a pull request, a new comment is saved on GitHub right away, but the person hasn't
    /// pressed the button for that yet. So there, `kept` holds what they typed, and it's
    /// [put aside](Self::put_aside) instead.
    pub(super) fn keep_draft(
        &mut self,
        draft: Option<Draft>,
        kept: Option<UnsentComment>,
        followed: &Followed,
        cx: &mut Context<Self>,
    ) {
        let Some(writing) = &mut self.writing else {
            return;
        };
        if let Target::Lines(pick) = writing.target
            && let Some(now) = followed.place(pick.file)
            && let Some(moves) = followed.moves(now)
            && let Ok(line) = moves.follow(pick.to)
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
        if let Some(target) = followed.target(writing.target, &self.files, cx) {
            writing.target = target;
            return;
        }
        self.put_away = Some(writing.input.focus_handle(cx));
        if !self.is_pull_request() {
            return self.end_writing(draft, cx);
        }
        // If the person was changing a comment, the review still has that comment as it was.
        self.writing = None;
        self.put_aside(kept);
    }

    /// Makes `draft` a comment, or puts back the one that was being changed when nothing is typed.
    fn end_writing(&mut self, draft: Option<Draft>, cx: &mut Context<Self>) {
        let Some(Writing { target, was, .. }) = self.writing.take() else {
            return;
        };
        let (file, draft) = (target.file(), draft.filter(|draft| !draft.text.is_empty()));
        let draft = draft.map(|draft| match draft.is_far {
            true => draft.on_file(),
            false => draft,
        });
        match (draft, was) {
            (Some(it), None) => {
                let comments = &mut self.comments;
                let id = comments.write(file, it.path, it.place, it.code, it.text);
                self.save(id, true, cx);
            }
            (Some(it), Some(was)) => {
                let (id, moved) = (was.id, was.thread.place != it.place);
                let changed = moved || was.text() != it.text;
                (self.comments).rewrite(was, Some(file), it.place, it.code, it.text);
                if changed {
                    self.save(id, moved, cx);
                }
            }
            (None, Some(was)) => {
                self.comments.restore(was);
                self.show_pending(cx);
            }
            (None, None) => {}
        }
    }

    /// Goes back to the page, on the last of the lines that were written on.
    fn leave_writing(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pick) = target.pick()
            && let Some((_, last)) = self.pick_lines(pick)
        {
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
        let Some(target) = self.comments.get(id).and_then(Comment::target) else {
            return;
        };
        let Some(comment) = self.comments.remove(id) else {
            return;
        };
        let text = comment.text();
        self.start_writing(target, text, Some(comment), window, cx);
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
        let Some(pick) = self.writing.as_ref().and_then(|it| it.target.pick()) else {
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
            self.move_writing(Target::Lines(Pick { file, from, to }), window, cx);
        }
    }

    pub(super) fn written_rows(&self) -> Option<RangeInclusive<usize>> {
        self.pick_rows(self.writing.as_ref()?.target.pick()?)
    }

    /// The row the box goes in, under the last of its lines or its file's name.
    pub(super) fn writing_row(&self) -> Option<Under> {
        let target = self.writing.as_ref()?.target;
        let line = match target {
            Target::Lines(pick) => Some(self.pick_lines(pick)?.1),
            Target::File(_) => None,
        };
        Some(Under {
            file: target.file(),
            line,
            kind: RowKind::Writing,
        })
    }

    /// Works out how tall the box is, which its lines and the page's width change, and has the page
    /// measured with it. Only for while the page draws.
    pub(super) fn measure_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.comment_box(window, cx) else {
            return;
        };
        let field = form.field_top(window, cx);
        let width = self.bounds.get().unwrap_or_default().size.width;
        let height = height_at(width, form, window, cx);
        if let Some(writing) = &mut self.writing {
            writing.field = field;
            if writing.height != height {
                writing.height = height;
                self.measured = None;
            }
        }
    }

    pub(super) fn writing_box(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let form = div()
            .key_context(WRITING)
            .on_action(cx.listener(Self::add_comment))
            .on_action(cx.listener(Self::take_line_above))
            .on_action(cx.listener(Self::take_line_below))
            .child(self.comment_box(window, cx)?);
        Some(form.into_any_element())
    }

    fn comment_box(&self, window: &Window, cx: &Context<Self>) -> Option<CommentBox> {
        let writing = self.writing.as_ref()?;
        let width = self.bounds.get()?.size.width;
        let input = writing.input.clone();
        let focused = input.focus_handle(cx).is_focused(window);
        let form = match writing.target {
            Target::File(_) => CommentBox::new("The whole file", input, width),
            Target::Lines(pick) => {
                let (lines, quoted) = self.names_of(pick)?;
                let pull_request = self.pull_request.as_ref().filter(|_| self.is_far(pick, cx));
                let far = pull_request.map(|pull_request| {
                    let reach = pull_request.forge.read(cx).comment_reach();
                    format!(
                        "GitHub only takes comments within {reach} lines of a change. This one \
                         goes on the whole file, with {quoted} quoted in it."
                    )
                });
                CommentBox::new(lines, input, width)
                    .when_some(far, CommentBox::to_file)
                    .on_grow(
                        view_callback(cx, |this: &mut Self, window, cx| {
                            this.take_line(false, window, cx)
                        }),
                        view_callback(cx, |this: &mut Self, window, cx| {
                            this.take_line(true, window, cx)
                        }),
                    )
            }
        };
        let form = form
            .focused(focused)
            .private(self.is_pull_request())
            .editing(writing.was.is_some())
            .keys(shortcut(&Dismiss, cx), shortcut(&AddComment, cx))
            .on_cancel(view_callback(cx, Self::cancel_writing))
            .on_add(view_callback(cx, |this: &mut Self, window, cx| {
                this.add_comment(&AddComment, window, cx)
            }));
        Some(form)
    }

    /// What the lines of `pick` are called at the top of the box, and in a sentence.
    fn names_of(&self, pick: Pick) -> Option<(String, String)> {
        let rows = self.pick_rows(pick)?;
        let picked = rows.clone();
        let picked = picked.filter(|&row| self.lines.rows[row].line().is_some());
        Some(match (picked.count(), numbers(&self.lines, rows)) {
            (1, Some(number)) => (format!("Line {number}"), format!("line {number}")),
            (1, None) => ("Removed line".into(), "the removed line".into()),
            (count, Some(numbers)) => (
                format!("{count} lines, {numbers}"),
                format!("lines {numbers}"),
            ),
            (count, None) => (format!("{count} removed lines"), "the removed lines".into()),
        })
    }
}
