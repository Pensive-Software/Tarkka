//! Stashing the uncommitted work and getting it back, and the Stashed row above Uncommitted that
//! pops the newest stash made on this branch.

use std::path::PathBuf;

use components::{ButtonStyle, Icon, IconName, TimelineNode, TimelineRow};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use model::{Changes, Notice, Restore, Restored};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ChangesEvent, ChangesPanel, unsaved::Taking};
use crate::{project::Control, root::ShowStashes, view_callback};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StashVerb {
    /// Brings it back and drops it.
    Pop,
    /// Brings it back and keeps it.
    Apply,
    Drop,
}

impl StashVerb {
    pub(crate) fn name(self) -> &'static str {
        match self {
            StashVerb::Pop => "Pop stash",
            StashVerb::Apply => "Apply stash",
            StashVerb::Drop => "Drop stash",
        }
    }
}

impl ChangesPanel {
    pub(crate) fn stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = self.worktree.state.read(cx).changes();
        if read.is_some_and(|changes| changes.uncommitted.is_empty()) {
            return self.show_notice(Control::Stash, Notice::hint("Nothing to stash"), cx);
        }
        if self.worktree.trusted_or_ask(cx, Self::stash) {
            self.take(Taking::Stash, window, cx);
        }
    }

    pub(super) fn stash_now(&mut self, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.run_git(
            Control::Stash,
            |projects, worktree, cx| projects.stash(worktree, unsaved, cx),
            |_, (), cx| cx.emit(ChangesEvent::UncommittedTaken),
            cx,
        );
    }

    /// One that comes back with conflicts opens the screen that settles them.
    pub(crate) fn use_stash(&mut self, verb: StashVerb, sha: SharedString, cx: &mut Context<Self>) {
        let control = Control::Stashed(verb);
        let restore = match verb {
            StashVerb::Pop => Restore::Pop,
            StashVerb::Apply => Restore::Apply,
            StashVerb::Drop => {
                return self.run_git(
                    control,
                    move |projects, worktree, cx| projects.drop_stash(worktree, sha, cx),
                    |_, (), _| {},
                    cx,
                );
            }
        };
        self.run_git(
            control,
            move |projects, worktree, cx| projects.restore_stash(worktree, sha, restore, cx),
            |_, restored, cx| {
                cx.emit(match restored {
                    Restored::Clean => ChangesEvent::StashRestored,
                    Restored::Conflicted { .. } => ChangesEvent::ResolvePicked(None),
                })
            },
            cx,
        );
    }

    /// Any stash's notice shows on Pop.
    pub(super) fn stashed(&self, changes: &Changes, cx: &mut Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let branch = self.worktree.branch(cx);
        let mut on_branch = changes.stashes_on(branch.as_deref().unwrap_or_default());
        let Some(newest) = on_branch.next() else {
            return div().into_any_element();
        };
        let count = 1 + on_branch.count();
        let sha = newest.sha.clone();
        let control = match self.notice.read(cx).shown().map(|(control, _)| control) {
            Some(control @ Control::Stashed(_)) => control,
            _ => Control::Stashed(StashVerb::Pop),
        };
        let busy = [StashVerb::Pop, StashVerb::Apply, StashVerb::Drop]
            .into_iter()
            .any(|verb| self.worktree.is_running(Control::Stashed(verb), cx));
        TimelineRow::new()
            .items_center()
            .h(density.row_height + dp(4.))
            .node(TimelineNode::Mark(
                Icon::new(IconName::Archive)
                    .size(IconSize::Medium)
                    .color(colors.text_faint)
                    .into_any_element(),
            ))
            .child(
                div()
                    .id("stashed")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1p5()
                    .h(density.row_height)
                    .ml_1()
                    .px_1()
                    .rounded(density.radius_md)
                    .hover(|label| label.bg(colors.surface_hover))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowStashes), cx))
                    .child(
                        div()
                            .typeset(density.body)
                            .text_color(colors.text_muted)
                            .child("Stashed"),
                    )
                    .child(
                        div()
                            .typeset(density.small)
                            .text_color(colors.text_faint)
                            .child(format!("{count} on this branch")),
                    ),
            )
            .when(
                self.is_shown(control, changes.offers_stashed(), cx),
                |row| {
                    row.child(
                        self.with_notice(
                            control,
                            self.result_button("pop", control, "Pop", cx)
                                .style(ButtonStyle::Outline)
                                .small()
                                .busy(busy)
                                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                                    this.use_stash(StashVerb::Pop, sha.clone(), cx)
                                })),
                            cx,
                        ),
                    )
                },
            )
            .into_any_element()
    }
}
