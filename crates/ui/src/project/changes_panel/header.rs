//! The panel's header: how far the branch is from its base, and the buttons that sync or abort.

use components::{
    ActionMenu, ConfirmButton, ConfirmState, FadeText, Icon, IconButton, IconName, MenuAction, Tone,
};
use gpui::{AnyElement, App, Context, Window, div, prelude::*};
use model::{Changes, Merged, Reconcile};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::ChangesPanel;
use crate::{
    popover::{self, Popover, PopoverHost},
    project::Control,
    view_callback, view_callback_with,
};

const WAYS: [Reconcile; 2] = [Reconcile::Merge, Reconcile::Rebase];

/// The menu of ways to bring the upstream in, under Pull.
#[derive(PartialEq)]
pub(super) struct PullMenu;

impl PopoverHost<PullMenu> for ChangesPanel {
    fn popover(&mut self) -> &mut Popover<PullMenu> {
        &mut self.pull_menu
    }
}

impl ChangesPanel {
    pub(super) fn header(&self, changes: &Changes, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        // A branch with no upstream yet has every commit to push.
        let ahead = changes.ahead_of_upstream();
        let pushing = self.worktree.is_running(Control::Push, cx);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(density.row_height + dp(12.))
            .pl_3()
            .pr_2()
            .border_b_1()
            .border_color(colors.border_subtle)
            .child(
                Icon::new(IconName::Cloud)
                    .size(IconSize::Medium)
                    .color(colors.text_faint),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml_1()
                    .typeset(density.small)
                    .text_color(colors.text_faint)
                    .children(changes.base.as_ref().map(|base| {
                        let ahead = format!("{} ahead of {}", changes.ahead_of_base(), base.branch);
                        FadeText::new(ahead, |colors| colors.surface_panel)
                    })),
            )
            .child(
                self.with_notice(
                    Control::Fetch,
                    IconButton::new("fetch", IconName::RefreshCw)
                        .tooltip("Fetch")
                        .busy(self.worktree.is_running(Control::Fetch, cx))
                        .outcome(self.notice.read(cx).tone(Control::Fetch))
                        .on_click(self.on_sync(Control::Fetch, cx)),
                    cx,
                ),
            )
            .children(self.render_abort(cx))
            .children(self.render_pull(changes, cx))
            .when(
                self.is_shown(Control::Push, ahead > 0 || pushing, cx),
                |header| {
                    header.child(
                        self.with_notice(
                            Control::Push,
                            self.result_button("push", Control::Push, ahead.to_string(), cx)
                                .icon(IconName::ArrowUpFromLine)
                                .small()
                                .busy(pushing)
                                .on_click(self.on_sync(Control::Push, cx)),
                            cx,
                        ),
                    )
                },
            )
            .children(self.header_tooltip(cx))
    }

    fn on_sync(
        &self,
        control: Control,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        view_callback(cx, move |this: &mut Self, _, cx| this.sync(control, cx))
    }

    /// A click moves the branch up to its upstream, or opens a menu of ways to bring it in when the
    /// branch has commits of its own too.
    pub(super) fn render_pull(
        &self,
        changes: &Changes,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let upstream = changes.upstream.as_ref();
        let behind = upstream.map_or(0, |upstream| upstream.behind);
        let ahead = changes.ahead_of_upstream();
        let offered = behind > 0 && changes.can_merge();
        let pulling = self.worktree.is_running(Control::Pull, cx);
        if !self.is_shown(Control::Pull, offered || pulling, cx) {
            return None;
        }
        let diverged = offered && ahead > 0;
        let opened = self.pull_menu.opened(&PullMenu).filter(|_| diverged);
        let button = self
            .result_button("pull", Control::Pull, behind.to_string(), cx)
            .icon(IconName::ArrowDownToLine)
            .small()
            .busy(pulling)
            // While it's open, a click here is outside the menu, which closes it.
            .when(opened.is_none(), |button| {
                button.on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                    if diverged {
                        this.open_popover(PullMenu, window, cx);
                    } else {
                        this.sync(Control::Pull, cx);
                    }
                }))
            });
        let menu = opened.map(|opened| {
            let remote = upstream.map_or("the upstream".into(), |it| it.remote.clone());
            let commits = |count: usize| match count {
                1 => "1 commit".to_owned(),
                count => format!("{count} commits"),
            };
            let merge = format!("Merge {} from {remote} in", commits(behind));
            let rebase = format!("Rebase {} onto {remote}", commits(ahead));
            // Git won't start a rebase over uncommitted work.
            let dirty = (!changes.can_rebase()).then_some("Commit or stash your changes first");
            let actions = [
                MenuAction::new(IconName::GitMerge, merge),
                MenuAction::new(IconName::GitCommitHorizontal, rebase).unavailable(dirty),
            ];
            ActionMenu::new("pull-menu", actions)
                .opened(opened)
                .on_pick(view_callback_with(
                    cx,
                    |this: &mut Self, index: usize, _, cx| this.pull_with(WAYS[index], cx),
                ))
                .on_close(popover::dismiss::<PullMenu, _>(cx))
        });
        let pull = div()
            .relative()
            .on_action(popover::close_on_escape::<PullMenu, _>(cx))
            .child(self.with_notice(Control::Pull, button, cx))
            .children(menu);
        Some(pull.into_any_element())
    }

    /// Stands where Pull does while there's something to abort. The first click asks and
    /// the second aborts.
    pub(super) fn render_abort(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let what = self.worktree.state.read(cx).abortable();
        let aborting = self.worktree.is_running(Control::Abort, cx);
        if !self.is_shown(Control::Abort, what.is_some() || aborting, cx) {
            return None;
        }
        let state = match self.notice.read(cx).tone(Control::Abort) {
            _ if aborting => ConfirmState::Running("Aborting…".into()),
            _ if self.aborting.is_some() => ConfirmState::Armed,
            Tone::Neutral => ConfirmState::Idle,
            tone => ConfirmState::Done(tone, self.result_label(Control::Abort, "", cx)),
        };
        let question = format!("Abort {}?", what.unwrap_or("it"));
        let button = ConfirmButton::new("abort", IconName::X, question)
            .icon_color(|colors| colors.diff_removed)
            .bordered()
            .state(state)
            .on_arm(view_callback(cx, |this: &mut Self, _, cx| {
                this.arm_abort(cx)
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| this.abort(cx)))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm_abort(cx);
            }));
        Some(
            self.with_notice(Control::Abort, button, cx)
                .into_any_element(),
        )
    }

    /// Does nothing once there's nothing left to abort, as while the button says how that went.
    pub(super) fn arm_abort(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let abortable = self.worktree.state.read(cx).abortable();
        self.aborting = abortable.and(changes.stopped());
        cx.notify();
    }

    /// Returns whether Abort was asking.
    pub(crate) fn disarm_abort(&mut self, cx: &mut Context<Self>) -> bool {
        let armed = self.aborting.take().is_some();
        if armed {
            cx.notify();
        }
        armed
    }

    fn pull_with(&mut self, how: Reconcile, cx: &mut Context<Self>) {
        self.run_git(
            Control::Pull,
            move |projects, worktree, cx| projects.pull_with(worktree, how, cx),
            |this, merged, cx| {
                if merged == Merged::Conflicted {
                    this.stopped(cx);
                }
            },
            cx,
        );
    }
}
