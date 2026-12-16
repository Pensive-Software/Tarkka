//! Deleting what a row of the palette's worktree list names, and leaving a worktree that's gone.

use std::path::PathBuf;

use gpui::{Context, Window};
use model::{Desktop, Loss, Notice, Notices, Origin, ProjectId};

use super::Tarkka;
use crate::palette::{Deletion, Target};

impl Tarkka {
    /// The worktree Git runs in for `project`: the one shown when it's the project's, or else
    /// its main one.
    pub(super) fn worktree_for_git(
        &self,
        project: ProjectId,
        cx: &Context<Self>,
    ) -> Option<PathBuf> {
        match self.shown_worktree(cx) {
            Some((shown, worktree)) if shown == project => Some(worktree.to_path_buf()),
            _ => {
                let project = self.projects.read(cx).project(project)?;
                Some(project.repository.root.clone())
            }
        }
    }

    /// Deletes the worktree or branch, losing work only as `loss` accepts. An untrusted
    /// repository asks for trust first, since Tarkka only reads it.
    pub(super) fn delete(
        &mut self,
        deletion: Deletion,
        loss: Loss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = deletion.project;
        if self.projects.read(cx).trusts(project) != Some(true) {
            self.close_palette(window, cx);
            self.ask_trust(window, cx);
            return;
        }
        let Some(from) = self.worktree_for_git(project, cx) else {
            return;
        };
        let deleted = self
            .projects
            .update(cx, |projects, cx| match deletion.target {
                Target::Worktree { folder, .. } => {
                    projects.remove_worktree(project, &from, folder, loss, cx)
                }
                Target::Branch(branch) => projects.delete_branch(project, &from, branch, loss, cx),
            });
        // The notices say how it went.
        deleted.detach();
    }

    /// Shows the project's main worktree, and says why, once the worktree shown is no longer one
    /// of the project's: another window deleted it, or something outside Tarkka did.
    pub(super) fn leave_deleted_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, worktree)) = self.shown_worktree(cx) else {
            return;
        };
        let Some(project) = self.projects.read(cx).project(id) else {
            return;
        };
        let repository = &project.repository;
        let listed = repository.worktrees.iter().any(|it| it.path == worktree);
        // A bare repository's own folder is never listed.
        if listed || repository.root == worktree {
            return;
        }
        let gone = Desktop::global(cx).shown(worktree);
        // A warning would wait in the badge, and the window changing needs saying now.
        let notice = Notice {
            detail: Some(format!("{gone}\nShowing {}'s main worktree", project.name).into()),
            ..Notice::done("Worktree deleted", Origin::Git)
        };
        self.show_project(id, window, cx);
        Notices::post(notice, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use components::PaletteEntry;
    use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
    use model::{
        Checkout, TrustedRepositories,
        fixtures::{self, HARBOR},
    };

    use super::*;
    use crate::palette::{Action, Keyword};

    const ROOT: &str = "~/code/harbor";
    /// On `fix/tooltip-clip`, which is merged and has nothing uncommitted. The list's third row.
    const MERGED: &str = "~/code/harbor-wt/tooltip-clip";
    /// On `agent/settings-search`, with uncommitted files and commits master lacks. The second.
    const SEARCH: &str = "~/code/harbor-wt/settings-search";

    /// Harbor's window on the worktrees agents left behind.
    fn harbor(cx: &mut TestAppContext) -> (Entity<Tarkka>, &mut VisualTestContext) {
        crate::test_support::init(cx);
        let projects = cx.new(|cx| fixtures::leftover_projects(cx));
        let (view, cx) =
            cx.add_window_view(|window, cx| Tarkka::new(projects, Some(HARBOR), window, cx));
        cx.run_until_parked();
        (view, cx)
    }

    fn list_worktrees(view: &Entity<Tarkka>, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| {
            view.open_palette_scoped(Keyword::Worktree, window, cx)
        });
        cx.run_until_parked();
    }

    /// Whether harbor still has a worktree at `folder`, and a branch named `branch`.
    fn has(
        view: &Entity<Tarkka>,
        folder: &str,
        branch: &str,
        cx: &mut VisualTestContext,
    ) -> (bool, bool) {
        view.read_with(cx, |tarkka, cx| {
            let repository = &tarkka.projects.read(cx).project(HARBOR).unwrap().repository;
            let worktree = repository
                .worktrees
                .iter()
                .any(|it| it.path == Path::new(folder));
            (
                worktree,
                repository.branches.iter().any(|it| it.name == branch),
            )
        })
    }

    /// Each toast's title and detail, oldest first.
    fn toasts(cx: &mut VisualTestContext) -> Vec<(String, String)> {
        let notices = cx.update(|_, cx| Notices::global(cx));
        notices.read_with(cx, |notices, _| {
            let said = notices.toasts().iter().map(|(_, notice)| {
                let detail = notice.detail.clone().unwrap_or_default();
                (notice.title.to_string(), detail.to_string())
            });
            said.collect()
        })
    }

    /// What the palette's rows in the section labeled `section` do.
    fn rows(view: &Entity<Tarkka>, section: &str, cx: &mut VisualTestContext) -> Vec<Action> {
        view.read_with(cx, |tarkka, cx| {
            let mut listed = tarkka.palette.read(cx).listed(cx).into_iter();
            let rows = listed.find(|(label, _)| label == section);
            rows.map(|(_, rows)| rows).unwrap_or_default()
        })
    }

    #[gpui::test]
    fn a_merged_worktree_goes_at_once_with_its_branch_and_the_list_stays_open(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        cx.simulate_keystrokes("down down shift-delete");
        cx.run_until_parked();
        assert_eq!(has(&view, MERGED, "fix/tooltip-clip", cx), (false, false));
        // The list shows it going, so nothing toasts.
        assert_eq!(toasts(cx), []);
        assert!(view.read_with(cx, |tarkka, _| tarkka.palette_open()));
    }

    #[gpui::test]
    fn a_worktree_with_uncommitted_files_asks_and_goes_on_enter(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        cx.simulate_keystrokes("down shift-delete");
        cx.run_until_parked();
        assert_eq!(
            has(&view, SEARCH, "agent/settings-search", cx),
            (true, true)
        );

        // Esc takes the question back and leaves the palette open, so Enter would switch.
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(view.read_with(cx, |tarkka, _| tarkka.palette_open()));

        cx.simulate_keystrokes("shift-delete enter");
        cx.run_until_parked();
        // Its branch has commits master lacks, so it stays.
        assert_eq!(
            has(&view, SEARCH, "agent/settings-search", cx),
            (false, true)
        );
        assert_eq!(toasts(cx), []);
        assert_eq!(shown(&view, cx), Path::new(ROOT), "Enter switched worktree");
    }

    #[gpui::test]
    fn a_deleted_worktrees_row_folds_shut_and_the_branch_it_kept_opens_below(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        let worktrees = "Worktrees in harbor";
        let search = Action::Open {
            project: HARBOR,
            worktree: Some(SEARCH.into()),
            new_window: false,
        };
        let kept = |rows: Vec<Action>| {
            rows.iter().any(|row| match row {
                Action::AddWorktree { checkout, .. } => {
                    *checkout == Checkout::Existing("agent/settings-search".into())
                }
                _ => false,
            })
        };
        let before = rows(&view, worktrees, cx);
        let at = before.iter().position(|row| row == &search).unwrap();
        assert!(!kept(rows(&view, "Branches without a worktree", cx)));

        cx.simulate_keystrokes("down shift-delete enter");
        cx.run_until_parked();
        assert!(!has(&view, SEARCH, "agent/settings-search", cx).0);
        // Its row stays where it was while it folds shut, doing nothing.
        let folding = rows(&view, worktrees, cx);
        assert_eq!(folding.len(), before.len());
        assert_eq!(folding[at], Action::None);
        assert!(kept(rows(&view, "Branches without a worktree", cx)));

        cx.executor().advance_clock(PaletteEntry::LEAVES_IN);
        cx.run_until_parked();
        assert_eq!(rows(&view, worktrees, cx).len(), before.len() - 1);
        assert!(!rows(&view, worktrees, cx).contains(&Action::None));
        assert!(kept(rows(&view, "Branches without a worktree", cx)));
    }

    #[gpui::test]
    fn moving_off_a_row_that_asks_takes_the_question_back(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        cx.simulate_keystrokes("down shift-delete down up enter");
        cx.run_until_parked();
        // Enter switched to it, as on any row.
        assert_eq!(
            has(&view, SEARCH, "agent/settings-search", cx),
            (true, true)
        );
        assert_eq!(shown(&view, cx), Path::new(SEARCH));
    }

    #[gpui::test]
    fn a_click_off_the_question_only_takes_it_back(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        // On the row's name, clear of its trash.
        let click_row = |row: &'static str, cx: &mut VisualTestContext| {
            let bounds = cx.debug_bounds(row).unwrap();
            let height = bounds.size.height;
            let name = bounds.origin + gpui::point(height, height / 2.);
            crate::test_support::click(cx, name);
            cx.run_until_parked();
        };
        cx.simulate_keystrokes("down");
        // On the row that asks, then on the one below it.
        for row in ["palette-entry-1", "palette-entry-2"] {
            cx.simulate_keystrokes("shift-delete");
            cx.run_until_parked();
            click_row(row, cx);
            assert_eq!(shown(&view, cx), Path::new(ROOT), "clicking {row}");
            assert!(view.read_with(cx, |tarkka, _| tarkka.palette_open()));
        }

        // With the question taken back, a click opens the row as usual.
        click_row("palette-entry-1", cx);
        assert_eq!(shown(&view, cx), Path::new(SEARCH));
        assert_eq!(
            has(&view, SEARCH, "agent/settings-search", cx),
            (true, true)
        );
    }

    #[gpui::test]
    fn enter_is_no_answer_once_the_row_that_asked_is_gone(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        list_worktrees(&view, cx);
        cx.simulate_keystrokes("down shift-delete");
        // Something else deletes it first, so the merged worktree takes its row.
        view.update(cx, |tarkka, cx| {
            tarkka.projects.update(cx, |projects, cx| {
                projects.forget_worktree(HARBOR, Path::new(SEARCH));
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(has(&view, MERGED, "fix/tooltip-clip", cx), (true, true));
        assert_eq!(shown(&view, cx), Path::new(MERGED), "Enter didn't switch");
    }

    #[gpui::test]
    fn deleting_in_an_untrusted_repository_asks_for_trust(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        view.update(cx, |tarkka, cx| {
            tarkka.projects.update(cx, |projects, cx| {
                projects.set_trusted_repositories(TrustedRepositories::default(), cx)
            })
        });
        cx.run_until_parked();
        // Not now, so the palette opens.
        cx.simulate_keystrokes("escape");
        list_worktrees(&view, cx);
        cx.simulate_keystrokes("down down shift-delete");
        cx.run_until_parked();
        assert!(view.read_with(cx, |tarkka, cx| tarkka.asking_trust(cx).is_some()));
        assert_eq!(has(&view, MERGED, "fix/tooltip-clip", cx), (true, true));
    }

    fn shown(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> PathBuf {
        view.read_with(cx, |tarkka, cx| {
            let (_, worktree) = tarkka.shown_worktree(cx).unwrap();
            worktree.to_path_buf()
        })
    }

    #[gpui::test]
    fn a_window_on_a_worktree_that_is_deleted_moves_to_the_main_one(cx: &mut TestAppContext) {
        let (view, cx) = harbor(cx);
        view.update_in(cx, |tarkka, window, cx| {
            tarkka.show_worktree(HARBOR, MERGED.into(), window, cx)
        });
        cx.run_until_parked();
        assert_eq!(shown(&view, cx), Path::new(MERGED));

        // As another window's list deletes it.
        let projects = view.read_with(cx, |tarkka, _| tarkka.projects.clone());
        projects
            .update(cx, |projects, cx| {
                projects.remove_worktree(HARBOR, Path::new(ROOT), MERGED.into(), Loss::Refuse, cx)
            })
            .detach();
        cx.run_until_parked();
        assert_eq!(shown(&view, cx), Path::new(ROOT));
        let moved = format!("{MERGED}\nShowing harbor's main worktree");
        // Said as soon as the worktree is gone, before the delete says how it went.
        assert_eq!(toasts(cx)[0], ("Worktree deleted".into(), moved));
    }
}
