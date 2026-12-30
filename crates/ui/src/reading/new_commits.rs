//! The notice that commits were pushed to a pull request after its page was opened, with a button to
//! show them.

use components::{Button, ButtonStyle, Icon, IconName};
use gpui::{Context, Div, SharedString, div, prelude::*};
use model::NewCommits;
use theme::{ActiveTheme, Typeset, dp};

use super::{ReadingView, loading::Loading};
use crate::view_callback;

pub(super) fn show_label(new: &NewCommits) -> &'static str {
    match new.count {
        Some(1) => "Show it",
        _ => "Show them",
    }
}

/// The start of a sentence that ends in "you haven't seen", such as "ragna pushed 2 commits".
pub(super) fn who_pushed(new: &NewCommits) -> SharedString {
    let commits = match new.count {
        Some(1) => "1 commit".into(),
        Some(count) => format!("{count} commits"),
        None => "commits".into(),
    };
    match (&new.by, new.count) {
        (Some(by), _) => format!("{by} pushed {commits}"),
        (None, Some(1)) => format!("There is {commits}"),
        (None, _) => format!("There are {commits}"),
    }
    .into()
}

impl ReadingView {
    /// The commits that were pushed after the ones on the page, or `None` when there are none.
    pub(super) fn new_commits(&self, cx: &Context<Self>) -> Option<NewCommits> {
        let done = matches!(self.loading, Loading::Done { .. });
        let pull_request = self.pull_request.as_ref().filter(|_| done)?;
        let full = pull_request.forge.read(cx).known().full()?;
        full.since(&pull_request.commits.head)
    }

    pub(super) fn new_commits_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let new = self.new_commits(cx)?;
        let says = match new.count {
            Some(1) => "1 new commit".into(),
            Some(count) => format!("{count} new commits"),
            None => "New commits".into(),
        };
        let colors = &cx.theme().colors;
        let icon = Icon::new(IconName::GitCommitHorizontal).color(colors.diff_modified);
        let show = Button::new("show-commits", show_label(&new))
            .style(ButtonStyle::Quiet)
            .small()
            .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.show_commits(cx)
            }));
        let notice = div()
            .debug_selector(|| "new-commits".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(dp(8.))
            .typeset(cx.density().small)
            .text_color(colors.text)
            .child(icon)
            .child(says)
            .child(self.retry.shown_on(show));
        Some(notice)
    }
}

#[cfg(test)]
mod tests;
