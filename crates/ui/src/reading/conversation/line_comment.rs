//! A comment on a pull request's code, as a row of its author's review that goes to where it is.

use std::rc::Rc;

use components::{Said, ThreadRow};
use gpui::{AnyElement, Context, SharedString, Window, prelude::*};
use model::{DiffLine, ForgeId, ReviewPlace, ReviewThread};

use crate::{
    reading::{
        ReadingView,
        comments::{CommentId, Status},
    },
    view_callback,
    written::Reader,
};

pub(super) struct LineComment {
    id: ForgeId,
    place: SharedString,
    /// Has the start of the first and only who wrote the others.
    said: Vec<Said>,
}

impl LineComment {
    /// `None` for one that isn't on the forge.
    pub fn new(thread: &ReviewThread, reader: &Reader) -> Option<Self> {
        let said = thread.comments.iter().enumerate().map(|(nth, comment)| {
            let text = match nth {
                0 => reader.read(&comment.text).document,
                _ => Rc::default(),
            };
            Said::new(comment.author.clone(), text)
        });
        Some(Self {
            id: thread.on_forge.as_ref()?.id.clone(),
            place: place(thread).into(),
            said: said.collect(),
        })
    }
}

/// Such as "hold.rs:10-12".
fn place(thread: &ReviewThread) -> String {
    let name = thread.path.file_name().unwrap_or(thread.path.as_os_str());
    let name = name.to_string_lossy();
    match thread.place {
        ReviewPlace::File => name.into_owned(),
        ReviewPlace::Outdated(_) => format!("{name}, old code"),
        ReviewPlace::Lines { first, last } => match (first, last) {
            (DiffLine::New(first), DiffLine::New(last)) if first != last => {
                format!("{name}:{}-{}", first + 1, last + 1)
            }
            (_, DiffLine::New(line)) | (DiffLine::New(line), _) => format!("{name}:{}", line + 1),
            _ => format!("{name}, removed"),
        },
    }
}

impl ReadingView {
    pub(super) fn line_comment_row(
        &self,
        line_comment: &LineComment,
        cx: &Context<Self>,
    ) -> AnyElement {
        let LineComment { id, place, said } = line_comment;
        // It comes with the files.
        let comment = self.comments.on_forge(id).map(|comment| comment.id);
        ThreadRow::new(
            SharedString::from(id.0.clone()),
            place.clone(),
            said.clone(),
        )
        .when_some(comment, |row, id| {
            row.on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                this.read_in_code(id, window, cx);
            }))
        })
        .into_any_element()
    }

    /// Goes to it in the code and opens it there. One with no line there opens in the list of
    /// comments, which has the code it was on.
    fn read_in_code(&mut self, id: CommentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.get(id) else {
            return;
        };
        let open = comment.state.is_open();
        if comment.row(&self.lines).is_some() {
            self.go_to_comment(id, window, cx);
            if !open {
                self.toggle_thread(id, cx);
            }
        } else {
            self.open_comments(Status::OnForge, cx);
            self.choose_comment(Some(id), window, cx);
        }
        window.focus(&self.focus_handle, cx);
    }
}
