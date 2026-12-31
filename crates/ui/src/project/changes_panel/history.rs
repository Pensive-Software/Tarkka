//! Expand and Collapse: every commit of the branch under the first few, read when it's asked for and
//! again when the branch moves.

use std::sync::Arc;

use components::{Button, ButtonStyle, TimelineLine, TimelineRow};
use gpui::{AnyElement, Context, SharedString, Task, div, prelude::*};
use model::History;
use theme::dp;

use super::ChangesPanel;
use crate::view_callback;

pub(super) struct Expanded {
    /// `None` until it's read, and the list stays folded.
    pub history: Option<Arc<History>>,
    /// What was checked out when a read last started.
    head: Option<SharedString>,
    _reading: Task<()>,
}

impl ChangesPanel {
    pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.expanded = None;
        if expanded {
            self.read_history(cx);
        }
        cx.notify();
    }

    pub(super) fn history(&self) -> Option<&Arc<History>> {
        self.expanded.as_ref()?.history.as_ref()
    }

    /// Reads the commits again if another one is checked out. The ones read before stay until then.
    pub(super) fn follow_head(&mut self, cx: &mut Context<Self>) {
        let head = &self.worktree.changes(cx).head;
        if (self.expanded.as_ref()).is_some_and(|expanded| expanded.head != *head) {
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
                match (read, &mut this.expanded) {
                    (Ok(history), Some(expanded)) => expanded.history = Some(Arc::new(history)),
                    (Err(_), Some(expanded)) if expanded.history.is_none() => this.expanded = None,
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        });
        self.expanded = Some(Expanded {
            history: self.history().cloned(),
            head: worktree.changes(cx).head.clone(),
            _reading,
        });
    }

    /// `ends_line` when no commit above it does, while it's folded.
    pub(super) fn expand_toggle(&self, ends_line: bool, cx: &mut Context<Self>) -> AnyElement {
        let expanded = self.history().is_some();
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
                        .busy(self.expanded.is_some() && !expanded)
                        .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                            this.set_expanded(!expanded, cx)
                        })),
                ),
            )
            .into_any_element()
    }
}
