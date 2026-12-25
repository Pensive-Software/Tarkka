//! The files a merge or a rebase stopped on, down the left of the conflict screen: how many Git has
//! as settled, and what each has left.

use components::{ListRow, RingFill, StatusRing};
use gpui::{App, Context, ElementId, SharedString, div, prelude::*};
use model::{FileChange, FileStatus};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{ConflictScreen, file::ConflictFile};
use crate::{
    changed_files::{Entry, FileLayout, count, folder_row, outline},
    project::changes_panel::status_color,
    view_callback_with,
};

pub(super) const WIDTH: Dp = dp(220.);

impl ConflictScreen {
    pub(super) fn files_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let layout = FileLayout::shown_in(self.worktree.scope(), cx);
        let round = &mut self.round;
        let shown = round.shown;
        let entries = outline::entries(layout, round.paths());
        let rows = outline::shown(&entries, Some(shown), &round.toggled);
        if round.followed.replace((shown, layout)) != Some((shown, layout))
            && let Some(row) = rows.iter().position(|row| row.stands_for(shown))
        {
            round.scroll.scroll_to_item(row);
        }
        let colors = &cx.theme().colors;
        let density = cx.density();
        let settled = self
            .round
            .files
            .iter()
            .filter(|it| it.is_settled(&self.worktree, cx));
        let says = match (settled.count(), self.round.files.len()) {
            (settled, all) if settled == all => "All settled".to_owned(),
            (settled, all) => format!("{settled} of {all} settled"),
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
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(density.row_height + dp(8.))
                    .child(small(says.into()).text_color(colors.text_muted))
                    .child(FileLayout::switch(self.worktree.scope(), cx)),
            )
            .child(
                div()
                    .id("conflict-file-rows")
                    .debug_selector(|| "conflict-file-rows".into())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.round.scroll)
                    .children(rows.into_iter().map(|row| self.row(row, cx))),
            )
            .children(clean.map(|clean| clean.py_1().text_color(colors.text_faint)))
    }

    fn row(&self, row: Entry, cx: &Context<Self>) -> ListRow {
        match row {
            Entry::File {
                index,
                depth,
                place,
            } => (self.file_row(index, &self.round.files[index], cx))
                .depth(depth)
                .when_some(place, ListRow::detail),
            Entry::Folder(folder) => {
                let open = folder.open;
                let files = &self.round.files[folder.files.clone()];
                let left = files.iter().map(|file| self.conflicts_left(file, cx)).sum();
                let id = format!("conflict-folder-{}", folder.path.display());
                folder_row(ElementId::Name(id.into()), &folder)
                    .selected(!open && folder.holds(Some(self.round.shown)))
                    .when(!open, |row| with_conflicts(row, left, cx))
                    .on_click(view_callback_with(
                        cx,
                        move |this: &mut Self, _: usize, _, cx| {
                            this.round.toggled.insert(folder.path.clone(), !open);
                            cx.notify()
                        },
                    ))
            }
        }
    }

    /// How many it has left to answer, none until it's read.
    fn conflicts_left(&self, file: &ConflictFile, cx: &Context<Self>) -> usize {
        if file.is_unread() || file.is_settled(&self.worktree, cx) {
            return 0;
        }
        let answered = file.answered(false, cx);
        answered.iter().filter(|answered| !**answered).count()
    }

    fn file_row(&self, at: usize, file: &ConflictFile, cx: &Context<Self>) -> ListRow {
        let id = |part: &str| ElementId::Name(format!("conflict-file-{part}-{at}").into());
        let settled = file.is_settled(&self.worktree, cx);
        let fill = if settled {
            RingFill::Checked
        } else if file.answered(settled, cx).contains(&true) {
            RingFill::Half
        } else {
            RingFill::Empty
        };
        let changes = self.worktree.changes(cx);
        // Settled as the branch had it, it isn't among the changes.
        let status = (changes.file(&file.path)).map_or(FileStatus::Modified, FileChange::status);
        let name = file.path.file_name().unwrap_or_default();
        let row = ListRow::new(id("row"), name.to_string_lossy().into_owned())
            .narrow()
            .leading(StatusRing::new(id("ring"), fill).color(status_color(status)))
            .selected(at == self.round.shown)
            .when(settled, ListRow::muted)
            .on_click(view_callback_with(
                cx,
                move |this: &mut Self, _: usize, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.show_file(at, cx)
                },
            ));
        with_conflicts(row, self.conflicts_left(file, cx), cx)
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

/// Says how many conflicts are `left` in what `row` is for, if any are.
fn with_conflicts(row: ListRow, left: usize, cx: &App) -> ListRow {
    row.when(left > 0, |row| {
        row.trailing(count(left, |colors| colors.diff_removed, cx))
    })
}
