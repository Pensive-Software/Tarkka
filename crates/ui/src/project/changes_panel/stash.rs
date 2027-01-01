//! Stashing the uncommitted work and getting it back, and the Stashed row above Uncommitted that
//! pops the newest stash made on this branch.

use std::{path::PathBuf, time::Duration};

use components::{Animate as _, ButtonStyle, Icon, IconName, TimelineNode, TimelineRow};
use gpui::{
    Animation, AnyElement, App, Context, SharedString, Task, Window, div, ease_in_out, prelude::*,
};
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

/// How long the Stashed row says that the last stash went, and how long it then takes to fold away.
const SAYS_FOR: Duration = Duration::from_secs(2);
const FOLD: Duration = Duration::from_millis(250);

/// The Stashed row once the branch's last stash went.
pub(super) struct LastStash {
    pub(super) folds: bool,
    pub(super) _leaves: Task<()>,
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

    fn has_stash(&self, changes: &Changes, cx: &App) -> bool {
        let branch = self.worktree.branch(cx).unwrap_or_default();
        changes.stashes_on(&branch).next().is_some()
    }

    fn uses_stash(&self, cx: &App) -> bool {
        let verbs = [StashVerb::Pop, StashVerb::Apply, StashVerb::Drop];
        let mut verbs = verbs.into_iter();
        verbs.any(|verb| self.worktree.is_running(Control::Stashed(verb), cx))
    }

    /// Without a stash, the row stays to say how the last one went. The changes are read before the
    /// work that took it ends, so it stays from then on.
    pub(super) fn shows_stashed(&self, changes: &Changes, cx: &App) -> bool {
        self.has_stash(changes, cx)
            || self.last_stash.is_some()
            || (self.lists_stashed() && self.uses_stash(cx))
    }

    /// Whatever the changes say now, since a read under way may still find that no stash is left.
    pub(super) fn keep_last_stash(&mut self, cx: &mut Context<Self>) {
        if !self.lists_stashed() {
            return;
        }
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAYS_FOR).await;
            this.update(cx, |this, cx| {
                if let Some(last) = &mut this.last_stash {
                    last.folds = true;
                }
                cx.notify();
            })
            .ok();
            cx.background_executor().timer(FOLD).await;
            this.update(cx, |this, cx| {
                this.last_stash = None;
                cx.notify();
            })
            .ok();
        });
        self.last_stash = Some(LastStash {
            folds: false,
            _leaves: leaves,
        });
    }

    /// Any stash's notice shows on Pop.
    pub(super) fn stashed(&self, changes: &Changes, cx: &mut Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let branch = self.worktree.branch(cx);
        let mut on_branch = changes.stashes_on(branch.as_deref().unwrap_or_default());
        let newest = on_branch.next().map(|newest| newest.sha.clone());
        let count = newest.is_some().then(|| 1 + on_branch.count());
        let folds = count.is_none() && self.last_stash.as_ref().is_some_and(|it| it.folds);
        let is_stashed = |control| matches!(control, Control::Stashed(_));
        let said = self.notice.read(cx).newest(is_stashed);
        let control = said.map_or(Control::Stashed(StashVerb::Pop), |(control, _)| control);
        let busy = self.uses_stash(cx);
        let height = density.row_height + dp(4.);
        let row = TimelineRow::new()
            .items_center()
            .h(height)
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
                    .children(count.map(|count| {
                        div()
                            .typeset(density.small)
                            .text_color(colors.text_faint)
                            .child(format!("{count} on this branch"))
                    })),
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
                                .when_some(newest, |button, sha| {
                                    button.on_click(view_callback(
                                        cx,
                                        move |this: &mut Self, _, cx| {
                                            this.use_stash(StashVerb::Pop, sha.clone(), cx)
                                        },
                                    ))
                                }),
                            cx,
                        ),
                    )
                },
            );
        if !folds {
            return row.into_any_element();
        }
        let fold = Animation::new(FOLD).with_easing(ease_in_out);
        div()
            .overflow_hidden()
            .child(row)
            .animate("fold-stashed", fold, move |row, delta| {
                row.h(height * (1. - delta)).opacity(1. - delta)
            })
            .into_any_element()
    }
}
