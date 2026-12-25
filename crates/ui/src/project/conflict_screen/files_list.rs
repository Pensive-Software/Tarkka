//! The files a merge or a rebase stopped on, down the left of the conflict screen: how many Git has
//! as settled, and what each has left.

use components::{ListRow, RingFill, StatusRing};
use gpui::{Context, ElementId, SharedString, div, prelude::*};
use model::{FileChange, FileStatus};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{ConflictScreen, file::ConflictFile};
use crate::{project::changes_panel::status_color, view_callback_with};

pub(super) const WIDTH: Dp = dp(220.);

impl ConflictScreen {
    pub(super) fn files_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let settled = self
            .round
            .files
            .iter()
            .filter(|it| it.is_settled(&self.worktree, cx));
        let says = match (settled.count(), self.round.files.len()) {
            (settled, all) if settled == all => "All settled".to_owned(),
            (settled, 1) => format!("{settled} of 1 file settled"),
            (settled, all) => format!("{settled} of {all} files settled"),
        };
        let small = |text: SharedString| {
            div()
                .debug_selector(|| format!("conflict-files:{text}"))
                .px_2()
                .typeset(density.small)
                .child(text)
        };
        let clean = self.merged_cleanly(cx).map(small);
        div()
            .id("conflict-files")
            .flex()
            .flex_col()
            .flex_none()
            .w(WIDTH)
            .p_2()
            .gap_0p5()
            .border_r_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .children(self.commits_list(cx))
            .child(
                small(says.into())
                    .pt_1()
                    .pb_1p5()
                    .text_color(colors.text_muted),
            )
            .child(
                div()
                    .id("conflict-file-rows")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(
                        (self.round.files.iter().enumerate())
                            .map(|(at, file)| self.row(at, file, cx)),
                    ),
            )
            .children(clean.map(|clean| clean.py_1().text_color(colors.text_faint)))
    }

    fn row(&self, at: usize, file: &ConflictFile, cx: &Context<Self>) -> ListRow {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let id = |part: &str| ElementId::Name(format!("conflict-file-{part}-{at}").into());
        let settled = file.is_settled(&self.worktree, cx);
        let answered = file.answered(settled, cx);
        let left = answered.iter().filter(|answered| !**answered).count();
        let fill = if settled {
            RingFill::Checked
        } else if left < answered.len() {
            RingFill::Half
        } else {
            RingFill::Empty
        };
        let changes = self.worktree.changes(cx);
        // Settled as the branch had it, it isn't among the changes.
        let status = (changes.file(&file.path)).map_or(FileStatus::Modified, FileChange::status);
        let row = ListRow::new(id("row"), file.label(&self.round.files))
            .leading(StatusRing::new(id("ring"), fill).color(status_color(status)))
            .selected(at == self.round.shown)
            .on_click(view_callback_with(
                cx,
                move |this: &mut Self, _: usize, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.show_file(at, cx)
                },
            ));
        if settled {
            return row.muted();
        }
        row.when(left > 0 && !file.is_unread(), |row| {
            row.trailing(
                div()
                    .typeset(density.small)
                    .text_color(colors.diff_removed)
                    .child(left.to_string()),
            )
        })
    }

    fn merged_cleanly(&self, cx: &Context<Self>) -> Option<SharedString> {
        let changes = self.worktree.changes(cx);
        let clean = changes
            .uncommitted
            .iter()
            .filter(|file| file.merged_in.is_some());
        match clean.count() {
            0 => None,
            1 => Some("1 other merged cleanly".into()),
            count => Some(format!("{count} others merged cleanly").into()),
        }
    }
}
