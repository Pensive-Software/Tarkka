//! The panel's header: how far the branch is from its base, then Fetch, Pull and Push, with the
//! ways out of a branch that diverged from its upstream or stopped partway through bringing it in,
//! and the strip under the header that says what's left to finish.

use components::{
    ActionMenu, ConfirmButton, ConfirmState, FadeText, Icon, IconButton, IconName, MenuAction,
    Opened, Tone, text_tooltip,
};
use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*};
use model::{Changes, InProgress, Merged, Reconcile};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::{project::Control, view_callback, view_callback_with};

/// The ways the Pull menu offers, in the order it lists them.
const WAYS: [Reconcile; 2] = [Reconcile::Merge, Reconcile::Rebase];

impl ChangesPanel {
    /// How far the branch is from its base, then fetch, pull and push.
    pub(super) fn header(&self, changes: &Changes, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        // A branch with no upstream yet has every commit to push.
        let ahead = changes.ahead_of_upstream();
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
                        FadeText::new(format!(
                            "{} ahead of {}",
                            changes.ahead_of_base(),
                            base.branch
                        ))
                    })),
            )
            .child(
                self.with_notice(
                    Control::Fetch,
                    IconButton::new("fetch", IconName::RefreshCw)
                        .tooltip("Fetch")
                        .busy(self.is_running(Control::Fetch, cx))
                        .outcome(self.notice.read(cx).tone(Control::Fetch))
                        .on_click(self.on_sync(Control::Fetch, cx)),
                    cx,
                ),
            )
            .children(self.render_abort(changes, cx))
            .children(self.render_pull(changes, cx))
            // It stays while its outcome shows, though its count is gone by then.
            .when(
                ahead > 0 || self.notice_on(Control::Push, cx).is_some(),
                |header| {
                    header.child(
                        self.with_notice(
                            Control::Push,
                            self.result_button("push", Control::Push, ahead.to_string(), cx)
                                .icon(IconName::ArrowUpFromLine)
                                .small()
                                .busy(self.is_running(Control::Push, cx))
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

    /// The header's Pull button, with how far behind the upstream the branch is. A click moves
    /// the branch up to it. When the branch has commits of its own too, a click opens a menu of
    /// the ways to bring the upstream in.
    pub(super) fn render_pull(
        &self,
        changes: &Changes,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let upstream = changes.upstream.as_ref();
        let behind = upstream.map_or(0, |upstream| upstream.behind);
        let ahead = changes.ahead_of_upstream();
        // It stays while its outcome shows, though its count is gone by then.
        let offered = behind > 0 && changes.can_merge();
        if !offered && self.notice_on(Control::Pull, cx).is_none() {
            return None;
        }
        let diverged = offered && ahead > 0;
        let button = self
            .result_button("pull", Control::Pull, behind.to_string(), cx)
            .icon(IconName::ArrowDownToLine)
            .small()
            .busy(self.is_running(Control::Pull, cx))
            .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                if diverged {
                    this.pull_menu = !this.pull_menu;
                    cx.notify();
                } else {
                    this.sync(Control::Pull, cx);
                }
            }));
        let menu = (diverged && self.pull_menu).then(|| {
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
                .opened(Opened::highlighting(self.pull_menu_highlighted))
                .on_pick(view_callback_with(
                    cx,
                    |this: &mut Self, index: usize, _, cx| this.pull_with(WAYS[index], cx),
                ))
                .on_close(view_callback(cx, |this: &mut Self, _, cx| {
                    this.pull_menu = false;
                    cx.notify();
                }))
        });
        let pull = div()
            .relative()
            .child(self.with_notice(Control::Pull, button, cx))
            .children(menu);
        Some(pull.into_any_element())
    }

    /// The header's Abort button, which stands where Pull does while a merge or a rebase is left
    /// to finish. The first click asks, by name. The second aborts, and a click anywhere else or
    /// Esc takes the question back.
    pub(super) fn render_abort(
        &self,
        changes: &Changes,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let what = match &changes.in_progress {
            Some(InProgress::Merge(_)) => Some("merge"),
            Some(InProgress::Rebase(_)) => Some("rebase"),
            None => None,
        };
        let aborting = self.is_running(Control::Abort, cx);
        // It stays while its outcome shows, though nothing is left to abort by then.
        if what.is_none() && !aborting && self.notice_on(Control::Abort, cx).is_none() {
            return None;
        }
        let state = match self.notice.read(cx).tone(Control::Abort) {
            _ if aborting => ConfirmState::Running("Aborting…".into()),
            _ if self.abort_armed && what.is_some() => ConfirmState::Armed,
            Tone::Neutral => ConfirmState::Idle,
            tone => ConfirmState::Done(tone, self.result_label(Control::Abort, "", cx)),
        };
        let question = format!("Abort {}?", what.unwrap_or("it"));
        let button = ConfirmButton::new("abort", IconName::X, question)
            .icon_color(|colors| colors.diff_removed)
            .bordered()
            .state(state)
            .on_arm(view_callback(cx, |this: &mut Self, _, cx| {
                this.abort_armed = true;
                cx.notify();
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| this.abort(cx)))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.abort_armed = false;
                cx.notify();
            }));
        Some(
            self.with_notice(Control::Abort, button, cx)
                .into_any_element(),
        )
    }

    /// Takes back the question Abort asks, as Esc does, and says whether it was asking.
    pub(crate) fn disarm_abort(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.abort_armed {
            return false;
        }
        self.abort_armed = false;
        cx.notify();
        true
    }

    /// Opens the Pull menu with the action at `highlighted` filled, as the pointer on it does.
    #[cfg(feature = "mocks")]
    pub fn show_pull_menu(&mut self, highlighted: Option<usize>, cx: &mut Context<Self>) {
        self.pull_menu = true;
        self.pull_menu_highlighted = highlighted;
        cx.notify();
    }

    /// Presses Abort once, which asks before it aborts.
    #[cfg(any(test, feature = "mocks"))]
    pub fn arm_abort(&mut self, cx: &mut Context<Self>) {
        self.abort_armed = true;
        cx.notify();
    }

    /// Brings the upstream in by `how`. A merge that stops on conflicts offers Git's message to
    /// commit it with.
    fn pull_with(&mut self, how: Reconcile, cx: &mut Context<Self>) {
        self.pull_menu = false;
        self.run_git(
            Control::Pull,
            move |projects, worktree, cx| projects.pull_with(worktree, how, cx),
            |this, merged, cx| {
                if merged == Merged::Conflicted {
                    this.offer_merge_message(cx);
                }
            },
            cx,
        );
    }

    /// Goes on with the rebase left to finish, as the commit box's button does once its
    /// conflicts are settled.
    pub(super) fn continue_rebase(&mut self, cx: &mut Context<Self>) {
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.continue_rebase(worktree, cx),
            |_, _, cx| cx.emit(ChangesEvent::UncommittedTaken),
            cx,
        );
    }

    /// Aborts the merge or the rebase left to finish.
    pub(crate) fn abort(&mut self, cx: &mut Context<Self>) {
        self.abort_armed = false;
        match self.changes(cx).in_progress {
            Some(InProgress::Merge(_)) => self.abort_merge(cx),
            Some(InProgress::Rebase(_)) => self.run_git(
                Control::Abort,
                |projects, worktree, cx| projects.abort_rebase(worktree, cx),
                |_, (), cx| cx.emit(ChangesEvent::UncommittedTaken),
                cx,
            ),
            None => {}
        }
    }

    /// Puts the worktree back as it was before the merge left to finish.
    fn abort_merge(&mut self, cx: &mut Context<Self>) {
        let merge_message = self.changes(cx).merging().map(|it| it.message.clone());
        self.run_git(
            Control::Abort,
            |projects, worktree, cx| projects.abort_merge(worktree, cx),
            move |this, (), cx| {
                // The message it offered goes with the merge.
                this.message.update(cx, |message, cx| {
                    if Some(message.text()) == merge_message.as_ref() {
                        message.set_text("", cx);
                    }
                })
            },
            cx,
        );
    }
}

/// What a merge or a rebase left to finish is bringing together, and how many conflicted files
/// are left before it can go on: a warning with the count, or a check once there are none. The
/// name gets its own line, since a remote branch's is often long. A rebase also says which of the
/// branch's commits it stopped on.
pub(super) fn unfinished_strip(
    unfinished: &InProgress,
    conflicts: usize,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let (colors, density) = (&theme.colors, cx.density());
    let (icon, doing, ready, name, stopped) = match unfinished {
        InProgress::Merge(merging) => (
            IconName::GitMerge,
            "Merging",
            "Ready to commit",
            merging.from.clone(),
            None,
        ),
        InProgress::Rebase(rebasing) => {
            let title = rebasing.message.lines().next().unwrap_or_default();
            let stopped = format!("Commit {} of {} · {title}", rebasing.step, rebasing.total);
            (
                IconName::GitCommitHorizontal,
                "Rebasing onto",
                "Ready to continue",
                rebasing.onto.clone(),
                Some(stopped),
            )
        }
    };
    let (left_icon, left) = match conflicts {
        0 => (IconName::Check, ready.to_string()),
        1 => (IconName::TriangleAlert, "1 conflicted file".to_string()),
        conflicts => (
            IconName::TriangleAlert,
            format!("{conflicts} conflicted files"),
        ),
    };
    let under_the_name = || div().min_w_0().pl(density.icon_sm + dp(8.));
    let faded = |text: SharedString| FadeText::new(text).background(|colors| colors.surface_raised);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_0p5()
        .mx_2()
        .mt_2()
        .px_2()
        .py_1p5()
        .rounded(density.radius_md)
        .border_1()
        .border_color(colors.warning_outline)
        .bg(colors.surface_raised)
        .typeset(density.small)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(colors.diff_modified)
                .child(
                    Icon::new(icon)
                        .size(IconSize::Small)
                        .color(colors.diff_modified),
                )
                .child(doing)
                .child(
                    div()
                        .id("left-to-finish")
                        .flex()
                        .items_center()
                        .gap_1()
                        .ml_auto()
                        .flex_none()
                        .text_color(colors.text_faint)
                        .tooltip(text_tooltip(left.into()))
                        .child(
                            Icon::new(left_icon)
                                .size(IconSize::Small)
                                .color(colors.text_faint),
                        )
                        .children((conflicts > 0).then(|| conflicts.to_string())),
                ),
        )
        .child(
            under_the_name()
                .font_family(theme.fonts.code.clone())
                .text_color(colors.text_strong)
                .child(faded(name)),
        )
        .children(stopped.map(|stopped| {
            under_the_name()
                .text_color(colors.text_faint)
                .child(faded(stopped.into()))
        }))
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::Arc};

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use model::{
        Changes, Projects, Severity,
        fixtures::{self, FakeGit, HARBOR_ROOT, TARKKA_ROOT},
    };

    use super::{super::in_view, *};
    use crate::project::ProjectView;

    /// A window on the sample repository at `root`, reading `git`.
    async fn window_on<'a>(
        git: FakeGit,
        root: &'static str,
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<ProjectView>,
        Entity<Projects>,
        &'a mut VisualTestContext,
    ) {
        let (view, projects, _, cx) = crate::test_support::project_window_on(git, root, cx).await;
        (view, projects, cx)
    }

    fn changes(
        projects: &Entity<Projects>,
        root: &str,
        cx: &mut VisualTestContext,
    ) -> Arc<Changes> {
        projects.read_with(cx, |projects, cx| {
            projects.changes(Path::new(root), cx).unwrap().clone()
        })
    }

    /// The severity and title of what shows on `control`.
    fn shown(
        view: &Entity<ProjectView>,
        control: Control,
        cx: &mut VisualTestContext,
    ) -> Option<(Severity, String)> {
        view.read_with(cx, |view, cx| {
            let notice = view.notice.read(cx).on(control)?;
            Some((notice.severity, notice.title.to_string()))
        })
    }

    #[gpui::test]
    async fn a_diverged_branch_pulls_by_the_way_picked_from_the_menu(cx: &mut TestAppContext) {
        let (view, projects, cx) = window_on(FakeGit::default(), TARKKA_ROOT, cx).await;
        let before = changes(&projects, TARKKA_ROOT, cx);
        // Behind and ahead of its upstream, with uncommitted files a rebase won't start over.
        assert!(before.upstream.as_ref().unwrap().behind > 0 && before.ahead_of_upstream() > 0);
        assert!(before.can_merge() && !before.can_rebase());

        let panel = in_view(&view, cx);
        panel.update(cx, |panel, cx| panel.pull_with(Reconcile::Rebase, cx));
        cx.run_until_parked();
        let refused = shown(&view, Control::Pull, cx).unwrap();
        assert_eq!(refused.0, Severity::Error);
        assert!(
            changes(&projects, TARKKA_ROOT, cx)
                .upstream
                .as_ref()
                .unwrap()
                .behind
                > 0
        );

        panel.update(cx, |panel, cx| panel.pull_with(Reconcile::Merge, cx));
        cx.run_until_parked();
        let pulled = shown(&view, Control::Pull, cx).unwrap();
        assert_eq!(pulled, (Severity::Success, "Pulled".to_owned()));
        assert_eq!(
            changes(&projects, TARKKA_ROOT, cx)
                .upstream
                .as_ref()
                .unwrap()
                .behind,
            0
        );
    }

    #[gpui::test]
    async fn abort_asks_once_then_ends_the_merge_and_says_so(cx: &mut TestAppContext) {
        let (view, projects, cx) = window_on(FakeGit::default(), HARBOR_ROOT, cx).await;
        assert!(changes(&projects, HARBOR_ROOT, cx).merging().is_some());
        let panel = in_view(&view, cx);
        let armed = |cx: &mut VisualTestContext| panel.read_with(cx, |panel, _| panel.abort_armed);
        assert!(!armed(cx));

        panel.update(cx, |panel, cx| panel.arm_abort(cx));
        assert!(armed(cx));
        // Esc takes the question back.
        view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
        cx.simulate_keystrokes("escape");
        assert!(!armed(cx));

        panel.update(cx, |panel, cx| panel.arm_abort(cx));
        view.update(cx, |view, cx| view.abort(cx));
        cx.run_until_parked();
        assert!(!armed(cx));
        let after = changes(&projects, HARBOR_ROOT, cx);
        assert!(after.in_progress.is_none());
        assert_eq!(after.conflicted_count(), 0);
        let aborted = shown(&view, Control::Abort, cx).unwrap();
        assert_eq!(aborted, (Severity::Success, "Aborted".to_owned()));
    }

    #[gpui::test]
    async fn the_commit_button_continues_a_rebase_once_its_conflicts_are_settled(
        cx: &mut TestAppContext,
    ) {
        let git = FakeGit::default();
        git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
        let (view, projects, cx) = window_on(git, HARBOR_ROOT, cx).await;
        let stopped = changes(&projects, HARBOR_ROOT, cx);
        assert!(stopped.rebasing().is_some() && !stopped.can_continue_rebase());
        let commit = |cx: &mut VisualTestContext| {
            view.update_in(cx, |view, window, cx| {
                view.commit_staged(&crate::project::CommitStaged, window, cx)
            });
            cx.run_until_parked();
        };

        // With a conflict left, the button says why it can't go on.
        commit(cx);
        let hint = shown(&view, Control::Commit, cx).unwrap();
        assert_eq!(hint.1, "Resolve the conflicts first");
        assert!(changes(&projects, HARBOR_ROOT, cx).rebasing().is_some());

        // Staging each conflicted file marks it resolved, and then it continues.
        view.update(cx, |view, cx| view.set_all_staged(true, cx));
        cx.run_until_parked();
        assert!(changes(&projects, HARBOR_ROOT, cx).can_continue_rebase());
        commit(cx);
        assert!(changes(&projects, HARBOR_ROOT, cx).in_progress.is_none());
        let rebased = shown(&view, Control::Commit, cx).unwrap();
        assert_eq!(rebased, (Severity::Success, "Rebased".to_owned()));
    }

    #[gpui::test]
    async fn abort_ends_a_rebase_too(cx: &mut TestAppContext) {
        let git = FakeGit::default();
        git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
        let (view, projects, cx) = window_on(git, HARBOR_ROOT, cx).await;
        view.update(cx, |view, cx| view.abort(cx));
        cx.run_until_parked();
        let after = changes(&projects, HARBOR_ROOT, cx);
        assert!(after.in_progress.is_none());
        assert_eq!(after.conflicted_count(), 0);
        let aborted = shown(&view, Control::Abort, cx).unwrap();
        assert_eq!(aborted, (Severity::Success, "Aborted".to_owned()));
    }
}
