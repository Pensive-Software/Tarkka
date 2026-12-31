//! Every commit of the branch, which Expand lists under the first few and a search looks through.
//! They're read for either, and again when the branch moves.

use std::sync::Arc;

use components::{Button, ButtonStyle, TimelineLine, TimelineRow};
use gpui::{AnyElement, Context, SharedString, Task, div, prelude::*};
use model::History;
use theme::dp;

use super::ChangesPanel;
use crate::view_callback;

pub(super) struct EveryCommit {
    /// `None` until it's read.
    history: Option<Arc<History>>,
    /// What was checked out when a read last started.
    head: Option<SharedString>,
    _reading: Task<()>,
}

impl ChangesPanel {
    pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.expanded = expanded;
        self.keep_history(cx);
        cx.notify();
    }

    /// Reads the commits unless they're read already, or forgets them once nothing shows them.
    pub(super) fn keep_history(&mut self, cx: &mut Context<Self>) {
        if !self.expanded && self.search.is_none() {
            self.every_commit = None;
        } else if self.every_commit.is_none() {
            self.read_history(cx);
        }
    }

    pub(super) fn history(&self) -> Option<&Arc<History>> {
        self.every_commit.as_ref()?.history.as_ref()
    }

    pub(super) fn is_reading_history(&self) -> bool {
        self.every_commit.is_some() && self.history().is_none()
    }

    /// Reads the commits again if another one is checked out. The ones read before stay until then.
    pub(super) fn follow_head(&mut self, cx: &mut Context<Self>) {
        let head = &self.worktree.changes(cx).head;
        if (self.every_commit.as_ref()).is_some_and(|commits| commits.head != *head) {
            self.read_history(cx);
        }
    }

    fn read_history(&mut self, cx: &mut Context<Self>) {
        let worktree = &self.worktree;
        let read = (worktree.projects)
            .update(cx, |projects, cx| projects.read_history(&worktree.path, cx));
        let _reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                match (read, &mut this.every_commit) {
                    (Ok(history), Some(commits)) => {
                        commits.history = Some(Arc::new(history));
                        this.find_commits(cx);
                    }
                    (Err(_), Some(commits)) if commits.history.is_none() => {
                        this.every_commit = None;
                        this.expanded = false;
                    }
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        });
        self.every_commit = Some(EveryCommit {
            history: self.history().cloned(),
            head: worktree.changes(cx).head.clone(),
            _reading,
        });
    }

    /// `ends_line` when no commit above it does, while it's folded.
    pub(super) fn expand_toggle(&self, ends_line: bool, cx: &mut Context<Self>) -> AnyElement {
        let expanded = self.expanded && self.history().is_some();
        let label = if expanded { "Collapse" } else { "Expand" };
        TimelineRow::new()
            .map(|row| match (expanded, ends_line) {
                (true, _) => row.line(TimelineLine::Solid),
                (false, true) => row.above(TimelineLine::Fade).node_y(dp(24.)),
                (false, false) => row,
            })
            .child(
                div().ml_1().pt_1().pb_2().child(
                    Button::new("earlier", label)
                        .style(ButtonStyle::Outline)
                        .small()
                        .busy(self.expanded && !expanded)
                        .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                            this.set_expanded(!expanded, cx)
                        })),
                ),
            )
            .into_any_element()
    }
}
