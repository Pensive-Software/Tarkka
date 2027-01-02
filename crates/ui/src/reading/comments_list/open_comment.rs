//! Draws what's under the open comment in the list.

use std::iter;

use components::{Button, ButtonRow, DiffRow, IconName, LineKind, ScrollBox};
use gpui::{AnyElement, App, Context, Div, IntoElement, Pixels, Window, div, prelude::*};
use model::{Document, ReviewPlace};
use theme::{ActiveTheme, Typeset};

use super::{
    super::{
        GoToLines, ReadingView,
        comments::Comment,
        saving::Saving,
        snippet::{SnippetRow, shortened, snippet},
    },
    Copying,
};
use crate::{
    editor::{LineStyle, code_style},
    shortcut::shortcut,
    view_callback,
};

impl ReadingView {
    /// Has the code the comment is on, and what can be done with it.
    pub(super) fn comment_detail(
        &self,
        comment: &Comment,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = comment.id;
        let copy = self.copy_button(Copying::Open(id), self.copy_label("this"), cx);
        let go = comment.lines().map(|_| {
            Button::new("go-to-lines", "Go to line")
                .when_some(shortcut(&GoToLines, cx), Button::shortcut)
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.go_to_lines(&GoToLines, window, cx)
                }))
        });
        let fix = match &comment.saving {
            Saving::Failed(failed) => failed.fix,
            _ => None,
        };
        let fix = fix.map(|fix| {
            Button::new("fix-comment", fix.label())
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.fix(id, fix, cx)
                }))
        });
        let still = matches!(comment.saving, Saving::Saved | Saving::Failed(_));
        let changes = (comment.is_one() && still).then(|| {
            let edit = comment.target().map(|_| {
                Button::new("edit-comment", "Edit").on_click(view_callback(
                    cx,
                    move |this: &mut Self, window, cx| {
                        this.close_comments(false, window, cx);
                        this.edit_comment(id, window, cx);
                    },
                ))
            });
            let delete = Button::new("delete-comment", "Delete").on_click(view_callback(
                cx,
                move |this: &mut Self, _, cx| {
                    this.comment_list.chosen = None;
                    this.delete_comment(id, cx);
                },
            ));
            fix.into_iter().chain(edit).chain([delete])
        });
        let reply = comment.can_reply().then(|| {
            Button::new("reply-to-comment", "Reply")
                .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.start_reply(id, window, cx)
                }))
        });
        let resolve = comment.can_resolve().then(|| {
            let label = match comment.thread.resolved {
                true => "Reopen",
                false => "Resolve",
            };
            Button::new("resolve-comment", label)
                .when(!comment.thread.resolved, |button| {
                    button.icon(IconName::Check)
                })
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.turn_resolved(id, cx)
                }))
        });
        let buttons = ButtonRow::new(
            width,
            iter::once(copy).chain(go),
            changes.into_iter().flatten().chain(reply).chain(resolve),
        );
        let reply_box = self.reply_box(comment, window, cx);
        let under = match reply_box {
            Some(reply_box) => reply_box.width(width).into_any_element(),
            None => buttons.into_any_element(),
        };
        div()
            .child(self.comment_code(comment, window, cx).mt_1p5().mb_2p5())
            .child(under)
    }

    fn comment_code(&self, comment: &Comment, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let style = code_style(window, cx);
        let style = LineStyle {
            viewport: &self.viewport,
            text: &style,
            wrap: None,
            notes: None,
            link: None,
        };
        let rows: Vec<AnyElement> = match &comment.thread.place {
            ReviewPlace::Outdated(diff) => diff.lines().map(outdated_line).collect(),
            ReviewPlace::File => Vec::new(),
            ReviewPlace::Lines { .. } => {
                let document = comment
                    .file
                    .and_then(|file| self.files[file].file.document.as_ref());
                let rows = self.comment_rows(comment).zip(document);
                rows.map(|(rows, document)| {
                    let document = document.read(cx);
                    shortened(snippet(&self.lines, rows))
                        .iter()
                        .map(|row| snippet_line(row, document, &style, window, cx))
                        .collect()
                })
                .unwrap_or_default()
            }
        };
        let code = div()
            .flex()
            .flex_col()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(theme.colors.text)
            .children(rows);
        let code = ScrollBox::new(("comment-code", comment.id), code);
        div().child(code)
    }
}

fn snippet_line(
    row: &SnippetRow,
    document: &Document,
    style: &LineStyle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let line = |row| match style.draw(document, row, window, cx) {
        Some(line) => line.into_any_element(),
        None => div().into_any_element(),
    };
    match row {
        SnippetRow::Line(row) => line(row),
        SnippetRow::Above(row) => div().opacity(0.65).child(line(row)).into_any_element(),
        SnippetRow::Cut(count) => {
            let cut = div()
                .text_color(cx.theme().colors.text_faint)
                .child(format!("{count} more lines"));
            DiffRow::new(LineKind::Context, None, cut).into_any_element()
        }
    }
}

/// The code has changed since. `line` starts with its `+`, `-` or space.
fn outdated_line(line: &str) -> AnyElement {
    let (kind, text) = match line.split_at_checked(1) {
        Some(("+", text)) => (LineKind::Added, text),
        Some(("-", text)) => (LineKind::Removed, text),
        Some((" ", text)) => (LineKind::Context, text),
        _ => (LineKind::Context, line),
    };
    DiffRow::new(kind, None, text.to_string()).into_any_element()
}
