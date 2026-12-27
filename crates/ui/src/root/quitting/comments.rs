//! The question about comments and reviews that weren't sent, which the app only keeps until it
//! quits.

use std::fmt::{self, Display, Formatter};

use components::{DialogComments, WarningDialog};
use gpui::{App, ClipboardItem, Context, SharedString, Window};
use model::{CommentsOn, UnsentPage, short_sha};

use super::{Asks, Leaving, Quitting};
use crate::{
    popover::PopoverHost,
    reading::{all_unsent, commented_place, prompt_for},
    root::Tarkka,
    view_callback,
};

impl Tarkka {
    /// Gives whether there are any to ask about.
    pub(super) fn ask_about_comments(
        &mut self,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let asks = !all_unsent(&self.projects, cx).is_empty();
        if asks {
            let asks = Asks::Comments;
            self.ask_before_quitting(Quitting { leaving, asks }, window, cx);
        }
        asks
    }

    /// The window stays open, since on some systems what's on the clipboard goes with the app.
    fn copy_comments(&mut self, leaving: Leaving, window: &mut Window, cx: &mut Context<Self>) {
        let pages = all_unsent(&self.projects, cx);
        cx.write_to_clipboard(ClipboardItem::new_string(prompt_for(&pages)));
        PopoverHost::<Quitting>::close_popover(self, window, cx);
        let asks = Asks::Copied(Unsent::on(&pages));
        self.ask_before_quitting(Quitting { leaving, asks }, window, cx);
    }

    /// `None` when there are none to ask about.
    pub(super) fn comments_dialog(
        &self,
        leaving: Leaving,
        cx: &mut Context<Self>,
    ) -> Option<WarningDialog> {
        let pages = all_unsent(&self.projects, cx);
        let unsent = Unsent::on(&pages);
        let (them, copy) = match unsent.count() {
            0 => return None,
            1 => ("it", "Copy as prompt".into()),
            2 => ("them", "Copy both as prompt".into()),
            count => ("them", format!("Copy all {count} as prompt")),
        };
        let title = format!("Copy {unsent} before {}?", leaving.acting());
        let text = format!("Tarkka only keeps {them} until it quits.");
        let mut summaries = pages.iter().filter_map(|page| page.summary.as_ref());
        let label = match summaries.any(|summary| summary.may_be_sent) {
            true => "Not sent, as far as Tarkka knows:",
            false => "Not sent:",
        };
        let comments = pages.iter().map(|page| DialogComments {
            on: self.reviewed(page, cx),
            summary: summary(page),
            comments: lines_and_texts(page),
        });
        let dialog = WarningDialog::new("quit", title, "", text, copy)
            .comments(label, comments.collect::<Vec<_>>())
            .on_confirm(view_callback(cx, move |this: &mut Self, window, cx| {
                this.copy_comments(leaving, window, cx)
            }))
            .on_discard("Don't copy", leave(leaving, cx));
        Some(dialog)
    }

    /// Names what was written on `page`.
    fn reviewed(&self, page: &UnsentPage, cx: &App) -> SharedString {
        match &page.on {
            CommentsOn::PullRequest { number, .. } => format!("#{number} {}", page.title),
            CommentsOn::Changes { worktree, source } => {
                let place = self.place(worktree, cx);
                match source.commit() {
                    Some(sha) => format!("Commit {} in {place}", short_sha(sha)),
                    None => format!("Uncommitted changes in {place}"),
                }
            }
        }
        .into()
    }
}

pub(super) fn copied_dialog(
    leaving: Leaving,
    unsent: Unsent,
    cx: &Context<Tarkka>,
) -> WarningDialog {
    let act = leaving.act();
    let (which, theyre) = match unsent.count() {
        1 => (format!("{unsent} is"), "It's"),
        2 => ("both are".into(), "They're"),
        count => (format!("all {count} are"), "They're"),
    };
    let title = format!("{act} now that {which} copied?");
    let text = format!(
        "{theyre} on your clipboard as one prompt. Paste it somewhere before you {}.",
        act.to_lowercase()
    );
    WarningDialog::new("quit", title, "", text, act).on_confirm(leave(leaving, cx))
}

/// Answers the last question about comments.
fn leave(leaving: Leaving, cx: &Context<Tarkka>) -> impl Fn(&mut Window, &mut App) + 'static {
    view_callback(cx, move |this: &mut Tarkka, window, cx| {
        PopoverHost::<Quitting>::close_popover(this, window, cx);
        this.leave(leaving, window, cx)
    })
}

/// How much is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::root) struct Unsent {
    pub summaries: usize,
    pub comments: usize,
}

impl Unsent {
    fn on(pages: &[UnsentPage]) -> Self {
        Self {
            summaries: pages.iter().filter(|page| page.summary.is_some()).count(),
            comments: pages.iter().map(|page| page.comments.len()).sum(),
        }
    }

    fn count(self) -> usize {
        self.summaries + self.comments
    }
}

/// Such as "your review summary and 2 comments".
impl Display for Unsent {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self.summaries {
            0 => {}
            1 => write!(f, "your review summary")?,
            count => write!(f, "{count} review summaries")?,
        }
        if self.summaries > 0 && self.comments > 0 {
            write!(f, " and ")?;
        }
        match self.comments {
            0 => Ok(()),
            1 if self.summaries == 1 => write!(f, "comment"),
            1 => write!(f, "your comment"),
            count => write!(f, "{count} comments"),
        }
    }
}

fn summary(page: &UnsentPage) -> Option<(SharedString, SharedString)> {
    let summary = page.summary.as_ref()?;
    let name = match summary.may_be_sent {
        true => "Summary, may be sent",
        false => "Summary",
    };
    Some((name.into(), on_one_line(&summary.text)))
}

fn on_one_line(text: &str) -> SharedString {
    let words = text.split_whitespace();
    words.collect::<Vec<_>>().join(" ").into()
}

fn lines_and_texts(page: &UnsentPage) -> Vec<(SharedString, SharedString)> {
    let comments = page.comments.iter().map(|comment| {
        let said = comment.thread.comments.iter();
        let said: Vec<_> = said.map(|comment| &*comment.text).collect();
        (
            commented_place(comment).into(),
            on_one_line(&said.join(" ")),
        )
    });
    comments.collect()
}
