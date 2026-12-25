//! The commits a rebase moves, over the files on the conflict screen: the ones it has made again,
//! the one that stopped, and the ones to come.

use std::cmp::Ordering;

use components::{FadeText, Icon, IconName, RingFill, StatusRing};
use gpui::{Context, Div, SharedString, div, prelude::*, relative};
use model::Replayed;
use theme::{ActiveTheme, ColorRole, IconSize, Typeset, dp};

use super::ConflictScreen;

/// How much of the column they take before they scroll.
const MOST: f32 = 0.4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Done,
    Stopped,
    ToCome,
}

impl ConflictScreen {
    pub(super) fn commits_list(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let changes = self.worktree.changes(cx);
        let rebasing = changes.rebasing().filter(|it| !it.commits.is_empty())?;
        let (colors, density) = (&cx.theme().colors, cx.density());
        let at = SharedString::from(rebasing.place());
        let rows = rebasing.commits.iter().enumerate().map(|(nth, commit)| {
            let progress = match (nth + 1).cmp(&rebasing.step) {
                Ordering::Less => Progress::Done,
                Ordering::Equal => Progress::Stopped,
                Ordering::Greater => Progress::ToCome,
            };
            row(nth, commit, progress, cx)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .max_h(relative(MOST))
                .mb_1p5()
                .pb_2()
                .border_b_1()
                .border_color(colors.border_subtle)
                .child(
                    div()
                        .debug_selector(|| format!("conflict-commits:{at}"))
                        .flex_none()
                        .px_2()
                        .pt_1()
                        .pb_1p5()
                        .typeset(density.small)
                        .text_color(colors.text_muted)
                        .child(at),
                )
                .child(
                    div()
                        .id("conflict-commit-rows")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.commits_scroll)
                        .children(rows),
                ),
        )
    }
}

fn row(nth: usize, commit: &Replayed, progress: Progress, cx: &Context<ConflictScreen>) -> Div {
    let (colors, density) = (&cx.theme().colors, cx.density());
    let ring = |color| {
        StatusRing::new(("conflict-commit", nth), RingFill::Empty)
            .color(color)
            .into_any_element()
    };
    let (mark, color) = match progress {
        Progress::Done => (
            Icon::new(IconName::Check)
                .size(IconSize::Small)
                .color(colors.diff_added)
                .into_any_element(),
            colors.text_muted,
        ),
        Progress::Stopped => (ring(|colors| colors.diff_modified), colors.text_strong),
        Progress::ToCome => (ring(|colors| colors.text_faint), colors.text_faint),
    };
    let stopped = progress == Progress::Stopped;
    let under: ColorRole = match stopped {
        true => |colors| colors.surface_selected,
        false => |colors| colors.surface_panel,
    };
    let title = commit.title.clone();
    div()
        .debug_selector(|| format!("conflict-commit:{title}"))
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(density.row_height)
        .px_2()
        .rounded(density.radius_md)
        .typeset(density.body)
        .text_color(color)
        .when(stopped, |row| row.bg(colors.surface_selected))
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(dp(14.))
                .child(mark),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(FadeText::new(commit.title.clone(), under)),
        )
}
