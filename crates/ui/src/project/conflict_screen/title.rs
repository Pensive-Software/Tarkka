//! What the title bar says while the conflict screen shows: the way back to the project, what's
//! being merged into what or rebased onto what, and Abort.

use components::{ClosingKbd, ConfirmButton, ConfirmState, Icon, IconName, fade_cut};
use gpui::{Context, SharedString, Window, div, prelude::*};
use model::InProgress;
use theme::{ActiveTheme, HAIRLINE, IconSize, Typeset, dp};

use super::{ConflictScreen, Leave, ScreenEvent, finishing::Ending};
use crate::{shortcut::shortcut, view_callback};

impl ConflictScreen {
    pub fn title(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (colors, density) = (&theme.colors, cx.density());
        let code = theme.fonts.code.clone();
        let named = |name: SharedString| {
            div()
                .font_family(code.clone())
                .text_color(colors.text_strong)
                .child(name)
        };
        let back = view_callback(cx, |_: &mut Self, _, cx| cx.emit(ScreenEvent::Left));
        let hovered = colors.surface_hover;
        let keys = shortcut(&Leave, cx)
            .map(|keys| ClosingKbd::new("leave-keys", keys).closed(self.is_typing(window, cx)));
        let back = div()
            .id("leave-conflicts")
            .debug_selector(|| "leave-conflicts".into())
            // The title bar under it moves the window.
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .h(dp(28.))
            .px_2()
            .rounded(density.radius_md)
            .text_color(colors.text_muted)
            .hover(move |back| back.bg(hovered))
            .on_click(move |_, window, cx| back(window, cx))
            .child(
                div().mr_1p5().child(
                    Icon::new(IconName::ArrowLeft)
                        .size(IconSize::Medium)
                        .color(colors.text_muted),
                ),
            )
            .child("Changes")
            .children(keys);
        let changes = self.worktree.changes(cx);
        let head = self.worktree.head(cx);
        let branch = head.and_then(|head| head.held().cloned());
        let branch = branch.unwrap_or_else(|| "HEAD".into());
        let doing = changes.in_progress.as_ref().map(|in_progress| {
            let (icon, doing, from, to, onto) = match in_progress {
                InProgress::Merge(merging) => (
                    IconName::GitMerge,
                    "Merging",
                    merging.from.clone(),
                    "into",
                    branch,
                ),
                InProgress::Rebase(rebasing) => (
                    IconName::GitCommitHorizontal,
                    "Rebasing",
                    branch,
                    "onto",
                    rebasing.onto.clone(),
                ),
            };
            let says = format!("{doing} {from} {to} {onto}");
            div()
                .debug_selector(|| format!("conflict-title:{says}"))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .child(
                    Icon::new(icon)
                        .size(IconSize::Medium)
                        .color(colors.diff_modified),
                )
                .child(doing)
                .child(named(from))
                .child(to)
                .child(named(onto))
                .child(fade_cut(|colors| colors.surface_panel, cx))
        });
        div()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .mr_3()
            .gap_3()
            .typeset(density.body)
            .text_color(colors.text)
            .child(back)
            .child(div().flex_none().w(HAIRLINE).h(dp(16.)).bg(colors.border))
            .children(doing)
    }

    /// Ends the merge or the rebase without what was answered. The first click asks.
    pub fn abort_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let changes = self.worktree.changes(cx);
        let name = changes.in_progress.as_ref().map_or("it", InProgress::name);
        let question = match self.has_answers(cx) {
            true => "Abort and lose your answers?".to_owned(),
            false => format!("Abort {name}?"),
        };
        let state = match self.ending {
            _ if self.is_aborting(cx) => ConfirmState::Running("Aborting…".into()),
            Ending::AbortArmed => ConfirmState::Armed,
            _ => ConfirmState::Idle,
        };
        let button = ConfirmButton::new("abort-conflicts", IconName::Undo2, question)
            .label(format!("Abort {name}"))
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
        // The title bar under it moves the window.
        div().occlude().mr_1().child(button)
    }
}
