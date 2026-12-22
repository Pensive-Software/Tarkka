//! Draws what's under the open comment in the list: the code it's on, and what can be done with
//! it.

use components::{Button, DiffRow, LineKind};
use gpui::{AnyElement, App, Context, Div, TextStyle, Window, div, prelude::*};
use model::ReviewPlace;
use theme::{ActiveTheme, Typeset};

use super::{
    super::{
        GoToLines, ReadingView,
        comments::Comment,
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
    /// The code the open comment is on, and what can be done with it.
    pub(super) fn comment_detail(
        &self,
        comment: &Comment,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = comment.id;
        let copied = self.has_copied(Copying::Open);
        let copy = Button::new(
            "copy-comment",
            if copied {
                "Copied"
            } else {
                "Copy this as prompt"
            },
        )
        .on_click(view_callback(cx, |this: &mut Self, _, cx| {
            this.copy(Copying::Open, cx)
        }));
        let go = comment.lines().map(|_| {
            Button::new("go-to-lines", "Go to line")
                .when_some(shortcut(&GoToLines, cx), Button::shortcut)
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.go_to_lines(&GoToLines, window, cx)
                }))
        });
        let changes = comment.unsent.then(|| {
            [
                Button::new("edit-comment", "Edit").on_click(view_callback(
                    cx,
                    move |this: &mut Self, window, cx| {
                        this.close_comments(false, window, cx);
                        this.edit_comment(id, window, cx);
                    },
                )),
                Button::new("delete-comment", "Delete").on_click(view_callback(
                    cx,
                    move |this: &mut Self, _, cx| {
                        this.comment_list.chosen = None;
                        this.delete_comment(id, cx);
                    },
                )),
            ]
        });
        div().child(self.comment_code(comment, window, cx)).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(copy)
                .children(go)
                .child(div().flex_1())
                .children(changes.into_iter().flatten()),
        )
    }

    fn comment_code(&self, comment: &Comment, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let colors = &theme.colors;
        let style = code_style(window, cx);
        let rows: Vec<AnyElement> = match &comment.thread.place {
            ReviewPlace::Outdated(diff) => diff.lines().map(outdated_line).collect(),
            ReviewPlace::Lines { .. } => {
                let document = comment
                    .file
                    .and_then(|file| self.files[file].file.document.as_ref());
                let rows = self.comment_rows(comment).zip(document);
                rows.map(|(rows, document)| {
                    let document = document.read(cx);
                    shortened(snippet(&self.lines, rows))
                        .iter()
                        .map(|row| self.snippet_line(row, document, &style, cx))
                        .collect()
                })
                .unwrap_or_default()
            }
        };
        div()
            .mt_1p5()
            .mb_2p5()
            .overflow_hidden()
            .rounded(cx.density().radius_md)
            .border_1()
            .border_color(colors.control_outline)
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(colors.text)
            .children(rows)
    }

    fn snippet_line(
        &self,
        row: &SnippetRow,
        document: &model::Document,
        text: &TextStyle,
        cx: &App,
    ) -> AnyElement {
        let style = LineStyle {
            viewport: &self.viewport,
            text,
            wrap: None,
        };
        let line = |row| match style.draw(document, row, cx) {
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
}

/// A line of code that has changed since, after its `+`, `-` or space.
fn outdated_line(line: &str) -> AnyElement {
    let (kind, text) = match line.split_at_checked(1) {
        Some(("+", text)) => (LineKind::Added, text),
        Some(("-", text)) => (LineKind::Removed, text),
        Some((" ", text)) => (LineKind::Context, text),
        _ => (LineKind::Context, line),
    };
    DiffRow::new(kind, None, text.to_string()).into_any_element()
}
