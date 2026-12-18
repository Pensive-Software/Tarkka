//! Settling a conflicted file that one side deleted, from the main view's header: where it was
//! deleted, then Keep, or Delete, which asks first when deleting would lose work, and on to the
//! next conflicted file either way.

use components::{Button, ButtonStyle, ConfirmButton, ConfirmState, IconName};
use gpui::{AnyElement, Context, div, prelude::*};
use model::ConflictSide;
use theme::ActiveTheme;

use super::ProjectView;
use crate::{editor::ConflictStep, view_callback};

/// What a mock does with a file one side deleted, once it's open.
#[cfg(feature = "mocks")]
#[derive(Clone, Copy)]
pub enum Settle {
    Keep,
    PressDelete,
}

impl ProjectView {
    /// Keeps the selected file, or presses Delete once, as soon as its sides are read.
    #[cfg(feature = "mocks")]
    pub fn settle_deleted_when_open(&mut self, settle: Settle, cx: &mut Context<Self>) {
        let mut settled = false;
        cx.observe(&self.half.editor, move |this, editor, cx| {
            if !settled && editor.read(cx).deleted_side(cx).is_some() {
                settled = true;
                match settle {
                    Settle::Keep => this.resolve(true, cx),
                    Settle::PressDelete => this.press_delete(cx),
                }
            }
        })
        .detach();
    }

    /// Where `side` deleted the selected file, with Keep and Delete.
    pub(super) fn render_deleted_side(
        &self,
        side: ConflictSide,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let deleted_on = self.half.editor.read(cx).deleted_on(side);
        let keep = Button::new("keep-file", "Keep")
            .icon(IconName::Check)
            .style(ButtonStyle::Outline)
            .small()
            .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.resolve(true, cx)
            }));
        let tooltip = match self.half.delete_file {
            ConfirmState::Armed => "Discards your edits",
            _ => "Delete file",
        };
        let delete = ConfirmButton::new("delete-file", IconName::Trash2, "Delete?")
            .bordered()
            .tooltip(tooltip)
            .state(self.half.delete_file.clone())
            .on_arm(view_callback(cx, |this: &mut Self, _, cx| {
                this.press_delete(cx)
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| {
                this.delete_selected(cx)
            }))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm_delete(cx);
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| format!("deleted-on:{deleted_on}"))
                    .text_color(cx.theme().colors.diff_modified)
                    .child(deleted_on),
            )
            .child(keep)
            .child(delete)
            .into_any_element()
    }

    /// Delete's first press: it asks when deleting would lose work Git has no copy of, and
    /// otherwise deletes.
    pub fn press_delete(&mut self, cx: &mut Context<Self>) {
        if self.half.editor.read(cx).deleting_loses_work(cx) {
            self.half.delete_file = ConfirmState::Armed;
            cx.notify();
        } else {
            self.delete_selected(cx);
        }
    }

    /// Takes back the question Delete asks. Says whether it was asking.
    pub(super) fn disarm_delete(&mut self, cx: &mut Context<Self>) -> bool {
        if self.half.delete_file != ConfirmState::Armed {
            return false;
        }
        self.half.delete_file = ConfirmState::Idle;
        cx.notify();
        true
    }

    /// Deletes the selected file, edits and all, which settles its conflict, then shows the next
    /// conflicted file.
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.selected().cloned() else {
            return;
        };
        if !self.trusted_or_ask(cx) {
            return;
        }
        let next = self.conflicted_file(&key.path, ConflictStep::Next, cx);
        // Auto-save mustn't write the file back while Git deletes it.
        let document = self.half.editor.read(cx).document().cloned();
        if let Some(document) = &document {
            document.update(cx, |document, _| document.cancel_pending_save());
        }
        self.half.delete_file = ConfirmState::Running("Deleting…".into());
        let worktree = self.worktree.clone();
        let delete = self.projects.update(cx, |projects, cx| {
            projects.delete_file(&worktree, &key.path, cx)
        });
        cx.spawn(async move |this, cx| {
            // A failure is reported, and the file stays to try again.
            let deleted = delete.await.is_ok();
            this.update(cx, |this, cx| {
                this.half.delete_file = ConfirmState::Idle;
                if let Some(document) = document.filter(|_| deleted) {
                    document.update(cx, |document, cx| document.discard_edits(cx));
                }
                if deleted && this.selected() == Some(&key) {
                    if let Some(next) = &next {
                        this.select_uncommitted_path(next, cx);
                    }
                    this.close_gone_files(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use model::{
        FileKey, FileStatus, GitBackend as _, Projects, Source, Staging, Version,
        fixtures::{self, DELETED_ON_OURS, DELETED_ON_THEIRS, FakeGit, HARBOR_ROOT, RefusedWrite},
    };

    use super::*;
    use crate::{project::tabs::TabId, test_support::ProjectWindow};

    /// The file after both deleted ones, which a merge left a conflict in.
    const NEXT: &str = "src/gui/layout.rs";

    /// A window on harbor, partway through a merge that left a file deleted on each side, showing
    /// the one at `path`.
    async fn window_on<'a>(path: &str, cx: &'a mut TestAppContext) -> ProjectWindow<'a> {
        let git = FakeGit::default();
        git.delete_on_each_side(Path::new(HARBOR_ROOT));
        window_during(git, path, cx).await
    }

    /// A window on harbor as `git` has it, showing the file at `path`.
    async fn window_during<'a>(
        git: FakeGit,
        path: &str,
        cx: &'a mut TestAppContext,
    ) -> ProjectWindow<'a> {
        let (view, projects, git, cx) =
            crate::test_support::project_window_on(git, HARBOR_ROOT, cx).await;
        view.update(cx, |view, cx| {
            view.select_uncommitted_path(Path::new(path), cx)
        });
        cx.run_until_parked();
        (view, projects, git, cx)
    }

    fn selected(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> PathBuf {
        view.read_with(cx, |view, _| view.selected().cloned().unwrap().path)
    }

    fn deleted_on(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<String> {
        view.read_with(cx, |view, cx| {
            let editor = view.half.editor.read(cx);
            Some(editor.deleted_on(editor.deleted_side(cx)?).to_string())
        })
    }

    /// How `path` is listed, if it's uncommitted.
    fn listed(
        projects: &Entity<Projects>,
        path: &str,
        cx: &mut VisualTestContext,
    ) -> Option<(FileStatus, Staging)> {
        projects.read_with(cx, |projects, cx| {
            let changes = projects.changes(Path::new(HARBOR_ROOT), cx).unwrap();
            let file = changes.file(Path::new(path))?;
            Some((file.status(), file.staging()))
        })
    }

    fn on_disk(git: &FakeGit, path: &str) -> Version {
        git.read_file(Path::new(HARBOR_ROOT), Path::new(path))
            .unwrap()
    }

    fn delete_state(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> ConfirmState {
        view.read_with(cx, |view, _| view.half.delete_file.clone())
    }

    #[gpui::test]
    async fn keep_stages_the_file_and_goes_on_to_the_next_conflicted_one(cx: &mut TestAppContext) {
        let (view, projects, git, cx) = window_on(DELETED_ON_THEIRS, cx).await;
        assert_eq!(deleted_on(&view, cx).as_deref(), Some("Deleted on master"));
        let kept = on_disk(&git, DELETED_ON_THEIRS);

        view.update(cx, |view, cx| view.resolve(true, cx));
        cx.run_until_parked();
        assert_eq!(on_disk(&git, DELETED_ON_THEIRS), kept);
        // Staged as it was on HEAD, it has nothing left to commit.
        assert_eq!(listed(&projects, DELETED_ON_THEIRS, cx), None);
        assert_eq!(selected(&view, cx), Path::new(NEXT));
    }

    #[gpui::test]
    async fn delete_with_nothing_to_lose_deletes_at_once_and_goes_on(cx: &mut TestAppContext) {
        let (view, projects, git, cx) = window_on(DELETED_ON_OURS, cx).await;
        assert_eq!(
            deleted_on(&view, cx).as_deref(),
            Some("Deleted on morgan/ui-scaling")
        );

        view.update(cx, |view, cx| view.press_delete(cx));
        cx.run_until_parked();
        assert_eq!(on_disk(&git, DELETED_ON_OURS), Version::Missing);
        // HEAD never had it, so nothing is left to commit.
        assert_eq!(listed(&projects, DELETED_ON_OURS, cx), None);
        assert_eq!(selected(&view, cx), Path::new(DELETED_ON_THEIRS));
        let deleted_tab = view.read_with(cx, |view, _| {
            view.half.tabs.position(&TabId::File(FileKey {
                source: Source::Uncommitted,
                path: DELETED_ON_OURS.into(),
            }))
        });
        assert_eq!(deleted_tab, None);
        assert_eq!(delete_state(&view, cx), ConfirmState::Idle);
    }

    #[gpui::test]
    async fn delete_asks_before_it_discards_unsaved_edits(cx: &mut TestAppContext) {
        let (view, projects, git, cx) = window_on(DELETED_ON_THEIRS, cx).await;
        let document = view.read_with(cx, |view, cx| {
            view.half.editor.read(cx).document().unwrap().clone()
        });
        document.update(cx, |document, cx| document.edit(0..0, "// edited\n", cx));

        view.update(cx, |view, cx| view.press_delete(cx));
        assert_eq!(delete_state(&view, cx), ConfirmState::Armed);
        // Esc takes the question back.
        view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
        cx.simulate_keystrokes("escape");
        assert_eq!(delete_state(&view, cx), ConfirmState::Idle);
        assert_ne!(on_disk(&git, DELETED_ON_THEIRS), Version::Missing);

        view.update(cx, |view, cx| view.press_delete(cx));
        view.update(cx, |view, cx| view.delete_selected(cx));
        cx.run_until_parked();
        assert_eq!(on_disk(&git, DELETED_ON_THEIRS), Version::Missing);
        let deleted = Some((FileStatus::Deleted, Staging::Staged));
        assert_eq!(listed(&projects, DELETED_ON_THEIRS, cx), deleted);
        assert!(!document.read_with(cx, |document, _| document.is_dirty()));
        assert_eq!(selected(&view, cx), Path::new(NEXT));
    }

    #[gpui::test]
    async fn a_failed_delete_keeps_the_edits_unsaved(cx: &mut TestAppContext) {
        let (view, _, git, cx) = window_on(DELETED_ON_THEIRS, cx).await;
        let document = view.read_with(cx, |view, cx| {
            view.half.editor.read(cx).document().unwrap().clone()
        });
        document.update(cx, |document, cx| document.edit(0..0, "// edited\n", cx));
        git.refuse_writes(Some(RefusedWrite::Delete));

        view.update(cx, |view, cx| view.press_delete(cx));
        view.update(cx, |view, cx| view.delete_selected(cx));
        cx.run_until_parked();
        assert_ne!(on_disk(&git, DELETED_ON_THEIRS), Version::Missing);
        assert!(document.read_with(cx, |document, _| document.is_dirty()));
        assert_eq!(selected(&view, cx), Path::new(DELETED_ON_THEIRS));
        assert_eq!(delete_state(&view, cx), ConfirmState::Idle);
    }

    #[gpui::test]
    async fn delete_asks_when_the_file_on_disk_isnt_the_side_that_kept_it(cx: &mut TestAppContext) {
        let git = FakeGit::default();
        let root = Path::new(HARBOR_ROOT);
        git.delete_on_each_side(root);
        git.write_file(root, Path::new(DELETED_ON_THEIRS), "// edited\n")
            .unwrap();
        let (view, _, _, cx) = window_during(git, DELETED_ON_THEIRS, cx).await;

        view.update(cx, |view, cx| view.press_delete(cx));
        assert_eq!(delete_state(&view, cx), ConfirmState::Armed);
    }

    #[gpui::test]
    async fn a_rebase_says_where_by_the_commit_it_replays(cx: &mut TestAppContext) {
        let git = FakeGit::default();
        git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
        git.delete_on_each_side(Path::new(HARBOR_ROOT));
        let (view, _, _, cx) = window_during(git, DELETED_ON_THEIRS, cx).await;
        assert_eq!(deleted_on(&view, cx).as_deref(), Some("Deleted on a3f19c2"));
    }
}
