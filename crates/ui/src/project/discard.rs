//! Discarding uncommitted files, from the Changes panel or the palette, and which file shows once
//! they're gone.

use std::path::{Path, PathBuf};

use gpui::{App, Context};
use model::{FileChange, FileKey, Source};

use super::{Panel, ProjectView, tabs::Tab};

impl ProjectView {
    /// Discards the uncommitted changes to the files at `paths`, and shows the Changes panel
    /// with its files unfolded, where the line that offers Undo takes their place. The file
    /// after them is shown when one of them was.
    pub(crate) fn discard(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() || !self.trusted_or_ask(cx) {
            return;
        }
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.set_uncommitted_open(true, cx));
        let next = self.shown_after(&paths, cx);
        let worktree = self.worktree.clone();
        let discard = self
            .projects
            .update(cx, |projects, cx| projects.discard(&worktree, &paths, cx));
        cx.spawn(async move |this, cx| {
            if discard.await.is_ok() {
                this.update(cx, |this, cx| this.show_after_discard(next, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// [`Self::discard`] for every uncommitted file.
    pub(crate) fn discard_all(&mut self, cx: &mut Context<Self>) {
        let changes = self.changes(cx);
        let paths = changes.uncommitted.iter().map(|file| file.path.clone());
        self.discard(paths.collect(), cx);
    }

    /// The file to show once those at `paths` are discarded, if the selected file is one of
    /// them: the next one down the list that stays, or else the last one above. The outer none
    /// is for a selection the discard leaves alone.
    fn shown_after(&self, paths: &[PathBuf], cx: &App) -> Option<Option<FileKey>> {
        let selected = self.selected_uncommitted()?;
        let changes = self.changes(cx);
        let files = &changes.uncommitted;
        let at = files.iter().position(|file| file.path == selected)?;
        if !paths.contains(&files[at].path) {
            return None;
        }
        let stays = |file: &&FileChange| !paths.contains(&file.path);
        let (above, below) = files.split_at(at);
        let next = below.iter().find(stays).or(above.iter().rfind(stays));
        Some(next.map(|file| uncommitted(&file.path)))
    }

    fn show_after_discard(&mut self, next: Option<Option<FileKey>>, cx: &mut Context<Self>) {
        let Some(next) = next else {
            return;
        };
        let discarded = self.selected().cloned();
        // The next file shows first, so closing the discarded one doesn't go back to another.
        if let Some(key) = next.filter(|key| self.changes(cx).find(key).is_some()) {
            self.select(key, None, cx);
        }
        let shown = |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if Some(&tab.key) == discarded.as_ref());
        self.close_tabs(shown, cx);
        self.show_first_if_none(cx);
    }
}

fn uncommitted(path: &Path) -> FileKey {
    FileKey {
        source: Source::Uncommitted,
        path: path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use model::fixtures;

    use super::*;
    use crate::test_support::{click, project_window};

    const PALETTE: &str = "crates/components/src/palette.rs";
    const ROW: &str = "crates/components/src/palette/row.rs";

    fn selected(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<PathBuf> {
        view.read_with(cx, |view, _| {
            view.selected_uncommitted().map(Path::to_path_buf)
        })
    }

    fn changed(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Vec<PathBuf> {
        view.read_with(cx, |view, cx| {
            let changes = view.changes(cx);
            changes
                .uncommitted
                .iter()
                .map(|file| file.path.clone())
                .collect()
        })
    }

    fn is_uncommitted(path: &str, view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |view, cx| {
            view.changes(cx).file(Path::new(path)).is_some()
        })
    }

    #[gpui::test]
    async fn undo_brings_a_discarded_file_back_and_shows_it(cx: &mut TestAppContext) {
        let (view, projects, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        view.update(cx, |view, cx| view.discard(vec![PALETTE.into()], cx));
        cx.run_until_parked();
        assert!(!is_uncommitted(PALETTE, &view, cx));
        // The file under it takes its place in the editor.
        assert_eq!(selected(&view, cx).as_deref(), Some(Path::new(ROW)));
        let discarded = projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(Path::new(fixtures::TARKKA_ROOT), cx);
            let discarded = state.unwrap().discarded();
            discarded.map(|it| it.paths.clone()).collect::<Vec<_>>()
        });
        assert_eq!(discarded, [[PathBuf::from(PALETTE)]]);

        let undo = cx.debug_bounds("undo-discard").expect("Undo isn't drawn");
        click(cx, undo.center());
        cx.run_until_parked();
        assert!(is_uncommitted(PALETTE, &view, cx));
        assert_eq!(selected(&view, cx).as_deref(), Some(Path::new(PALETTE)));
        assert!(cx.debug_bounds("undo-discard").is_none());
    }

    #[gpui::test]
    async fn the_file_under_a_discarded_one_is_shown_or_else_the_one_above(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let files = changed(&view, cx);
        let [.., above, last] = &files[..] else {
            panic!("the sample has too few files");
        };
        view.update(cx, |view, cx| {
            view.select(uncommitted(&files[1]), None, cx);
            view.discard(vec![files[1].clone()], cx)
        });
        cx.run_until_parked();
        assert_eq!(selected(&view, cx).as_ref(), Some(&files[2]));

        view.update(cx, |view, cx| {
            view.select(uncommitted(last), None, cx);
            view.discard(vec![last.clone()], cx)
        });
        cx.run_until_parked();
        assert_eq!(selected(&view, cx).as_ref(), Some(above));
    }

    #[gpui::test]
    async fn discarding_the_one_open_file_shows_the_next_in_its_tab(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let files = changed(&view, cx);
        view.update_in(cx, |view, window, cx| {
            view.select(uncommitted(&files[1]), None, cx);
            view.close_tab(0, window, cx);
            view.discard(vec![files[1].clone()], cx)
        });
        cx.run_until_parked();
        let open = view.read_with(cx, |view, _| {
            let files = view.half.tabs.iter().filter_map(|tab| match tab {
                Tab::File(tab) => Some(tab.key.path.clone()),
                Tab::Item(_) => None,
            });
            files.collect::<Vec<_>>()
        });
        assert_eq!(open, [files[2].clone()]);
    }

    #[gpui::test]
    async fn discarding_a_file_that_isnt_shown_leaves_the_selection(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        view.update(cx, |view, cx| view.discard(vec![ROW.into()], cx));
        cx.run_until_parked();
        assert!(!is_uncommitted(ROW, &view, cx));
        assert_eq!(selected(&view, cx).as_deref(), Some(Path::new(PALETTE)));
    }

    #[gpui::test]
    async fn discarding_everything_leaves_one_line_and_nothing_selected(cx: &mut TestAppContext) {
        let (view, projects, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        view.update(cx, |view, cx| view.discard_all(cx));
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            assert!(view.changes(cx).uncommitted.is_empty())
        });
        assert_eq!(selected(&view, cx), None);
        let discards = projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(Path::new(fixtures::TARKKA_ROOT), cx);
            state.unwrap().discarded().count()
        });
        assert_eq!(discards, 1);
        assert!(cx.debug_bounds("undo-discard").is_some());
    }
}
