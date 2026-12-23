//! One mock per board on the app shell canvas: the tarkka project's window in each state,
//! built from the sample changes, then harbor's window partway through a merge.

mod reading_tab;

use std::sync::Arc;

use gpui::{AnyView, App, Context, Entity, Window, prelude::*};
use mock::Mock;
use model::{
    FileChange, FileKey, Notice, Notices, Operation, Origin, ProjectId, Projects, Restore, Source,
    Terminals,
    fixtures::{self, DELETED_ON_OURS, DELETED_ON_THEIRS, FailingRead, FakePty, HARBOR, TARKKA},
    stash_conflicted,
};
use theme::{DensityPreset, Theme};

use super::{
    Control, FileLayout, Panel, ProjectView, StashVerb,
    changes_panel::{ChangesPanel, Rewrite},
    files_options::{FileIcons, ICONS},
    main_view::{MainView, mocks::Settle, split::Side, tabs::TabId},
    rail::NARROWEST,
    tab_options::{PATH_ROW, TABS, TabsMode},
};
use crate::{
    editor::{CONFLICT_LAYOUT, ConflictLayout, Mode, SAVE, SaveMode},
    mock_window,
    pull_requests::{self, Finder},
};

/// Git's refusal of a push the remote is ahead of.
const PUSH_REJECTED: &str = "`git push --quiet` failed in ~/Projects/tarkka: \
    ! [rejected] feat/command-palette -> feat/command-palette (fetch first)";

impl ProjectView {
    /// Shows the pull requests `finder` has, and returns their page.
    pub(crate) fn set_pull_requests(
        &mut self,
        finder: Entity<Finder>,
        cx: &mut Context<Self>,
    ) -> Entity<pull_requests::Page> {
        let projects = self.worktree.projects.clone();
        let (panel, page) = pull_requests::views(finder, projects, cx);
        (self.rail).update(cx, |rail, _| rail.set_pull_requests(panel.into()));
        self.pull_requests = Some(page.clone().into());
        self.show_panel(Panel::PullRequests, cx);
        page
    }

    /// Shows that `control` isn't wired up yet, as if it had just been used.
    pub fn show_not_wired(&mut self, control: Control, cx: &mut Context<Self>) {
        self.show_lasting(control, Notice::not_wired(control.name()), cx);
    }

    /// Shows that `control` failed with Git's `error`, as if it had just been used.
    pub fn show_failure(&mut self, control: Control, error: &str, cx: &mut Context<Self>) {
        let error = anyhow::anyhow!(error.to_owned());
        let failed = control.work().expect("the control runs Git").failed();
        let notice = Notice::failed(failed, Origin::Git, &error);
        self.show_lasting(control, notice, cx);
    }

    /// Shows that Git did what `control` asked, as if it had just answered.
    pub fn show_done(&mut self, control: Control, cx: &mut Context<Self>) {
        let done = control.work().expect("the control runs Git").done();
        self.show_lasting(control, Notice::done(done, Origin::Git), cx);
    }

    /// Shows `notice` on `control`, as if it had just been used.
    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.show_lasting(control, notice, cx));
    }

    /// Shows the Git command `control` starts running, as if it had just been used.
    pub fn show_running(&mut self, control: Control, cx: &mut Context<Self>) {
        let work = control.work().expect("the control runs Git");
        let operation = Operation::git(&self.worktree.path, work);
        self.worktree
            .projects
            .update(cx, |projects, _| projects.show_running(operation));
        cx.notify();
    }

    /// Says the merge stopped on conflicts, as if it just had.
    pub(crate) fn merge_stopped(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.merge_stopped(cx));
    }

    /// Picks how the shown panel shows files, as the mode switcher does.
    pub(crate) fn set_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.keep_editor_mode(mode, cx);
        let changes_shown = self.panel(cx) == Panel::Changes;
        (self.main_view).update(cx, |main_view, cx| {
            main_view.follow_panel(changes_shown, mode, cx)
        });
    }
}

/// A commit message with a title and a description, both longer than the commit box is wide.
const LONG_MESSAGE: &str = "fix: keep the tooltip inside the window when its button sits against \
                            the right edge\n\nIt was placed before its width was known.";

pub(crate) fn mocks() -> Vec<Mock> {
    let mut mocks = window_mocks();
    mocks.extend(reading_tab::mocks());
    mocks
}

fn window_mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("project", "opened", |window, cx| {
            mock_window::opened_on(fixtures::projects(cx), Some(TARKKA), window, cx).into()
        }),
        mock_window::mock("project", "some_staged", |window, cx| {
            framed(untouched, window, cx)
        }),
        mock_window::mock("project", "all_staged", |window, cx| {
            framed_panel(|panel, _, cx| panel.set_all_staged(true, cx), window, cx)
        }),
        mock_window::mock("project", "nothing_staged", |window, cx| {
            framed_panel(|panel, _, cx| panel.set_all_staged(false, cx), window, cx)
        }),
        mock_window::mock("project", "uncommitted_folded", |window, cx| {
            framed_panel(
                |panel, _, cx| panel.set_uncommitted_open(false, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "uncommitted_folded_narrowest", |window, cx| {
            framed(
                |view, _, cx| {
                    view.set_panel_width(NARROWEST, cx);
                    (view.changes_panel)
                        .update(cx, |panel, cx| panel.set_uncommitted_open(false, cx))
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "commit_open", |window, cx| {
            framed_panel(
                |panel, _, cx| panel.toggle_commit("5e35ea9".into(), cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "earlier_expanded", |window, cx| {
            framed_panel(
                |panel, _, cx| panel.set_earlier_expanded(true, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "merges_hidden", |window, cx| {
            framed(
                |view, _, cx| {
                    settings::Settings::load("show_merge_commits = false\n", cx);
                    let project = view.worktree.project;
                    (view.worktree.projects).update(cx, |projects, cx| {
                        projects.set_merges_shown(project, false, cx)
                    });
                    (view.changes_panel)
                        .update(cx, |panel, cx| panel.set_earlier_expanded(true, cx));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "hovering_a_file", |window, cx| {
            framed_panel(|panel, _, cx| panel.show_path(1, cx), window, cx)
        }),
        mock_window::mock("project", "path_copied", |window, cx| {
            framed_panel(|panel, _, cx| panel.show_copied(1, cx), window, cx)
        }),
        mock_window::mock("project", "syncing", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_running(Control::Fetch, cx);
                    view.show_running(Control::Push, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "push_failed", |window, cx| {
            framed(
                |view, _, cx| view.show_failure(Control::Push, PUSH_REJECTED, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "push_failed_fetched", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_failure(Control::Push, PUSH_REJECTED, cx);
                    view.show_done(Control::Fetch, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "pull_and_push_failed", |window, cx| {
            framed(
                |view, _, cx| {
                    let error = "`git pull --ff-only --quiet` failed in ~/Projects/tarkka: \
                        fatal: Not possible to fast-forward, aborting.";
                    view.show_failure(Control::Pull, error, cx);
                    view.show_failure(Control::Push, PUSH_REJECTED, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "pushed", |window, cx| {
            framed(|view, _, cx| view.show_done(Control::Push, cx), window, cx)
        }),
        mock_window::mock("project", "pull_requests_not_wired", |window, cx| {
            framed(
                |view, _, cx| view.show_not_wired(Control::Panel(Panel::PullRequests), cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "committing", |window, cx| {
            framed(
                |view, _, cx| view.show_running(Control::Commit, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "committed", |window, cx| {
            framed(
                |view, _, cx| view.show_done(Control::Commit, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "commit_failed", |window, cx| {
            framed(
                |view, _, cx| {
                    let error = "`git commit -q --file=-` failed in ~/Projects/tarkka: \
                        Author identity unknown";
                    view.show_failure(Control::Commit, error, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "stashed", |window, cx| {
            stashed(|files| files.clear(), untouched, window, cx)
        }),
        mock_window::fixed("project", "stashed_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            stashed(|files| files.clear(), untouched, window, cx)
        }),
        mock_window::mock("project", "nothing_to_stash", |window, cx| {
            framed_on(
                fixtures::clean_projects(),
                TARKKA,
                |view, _, cx| {
                    view.show_lasting(Control::Stash, Notice::hint("Nothing to stash"), cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "stash_popped_with_conflicts", |window, cx| {
            framed_on(
                fixtures::stash_popped_projects(cx),
                TARKKA,
                |view, _, cx| {
                    let control = Control::Stashed(StashVerb::Pop);
                    view.show_lasting(control, stash_conflicted(Restore::Pop), cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "stash_pop_refused", |window, cx| {
            stashed(
                |_| {},
                |view, _, cx| {
                    let error = "`git stash apply --quiet 57a5c0de1` failed in ~/Projects/tarkka: \
                        error: Your local changes to the following files would be overwritten by \
                        merge: crates/components/src/palette.rs";
                    view.show_failure(Control::Stashed(StashVerb::Pop), error, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "file_menu", |window, cx| {
            framed_panel(
                |panel, window, cx| {
                    let at = at(window, 150., 142.);
                    let path = "crates/components/src/palette.rs";
                    panel.show_changes_menu(Some(path), at, Some(0), window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "file_menu_on_new_file", |window, cx| {
            framed_panel(
                |panel, window, cx| {
                    let at = at(window, 150., 172.);
                    let path = "crates/components/src/palette/row.rs";
                    panel.show_changes_menu(Some(path), at, None, window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "more_menu", |window, cx| {
            framed_panel(
                |panel, window, cx| {
                    let at = at(window, 232., 110.);
                    panel.show_changes_menu(None, at, Some(1), window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "discarded", |window, cx| {
            discarded(|file| file.name() == "palette.rs", window, cx)
        }),
        mock_window::mock("project", "deleted", |window, cx| {
            discarded(|file| file.name() == "row.rs", window, cx)
        }),
        mock_window::mock("project", "all_discarded", |window, cx| {
            discarded(|_| true, window, cx)
        }),
        mock_window::fixed("project", "discarded_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            discarded(|file| file.name() == "palette.rs", window, cx)
        }),
        mock_window::mock("project", "commit_menu", |window, cx| {
            framed_panel(
                |panel, window, cx| {
                    let at = at(window, 190., 388.);
                    panel.show_commit_menu(at, Some(0), window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "amending", |window, cx| {
            framed(ProjectView::start_amend, window, cx)
        }),
        mock_window::fixed("project", "amending_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(ProjectView::start_amend, window, cx)
        }),
        mock_window::mock("project", "long_message_narrowest", |window, cx| {
            framed(
                |view, window, cx| {
                    view.set_panel_width(NARROWEST, cx);
                    view.changes_panel.update(cx, |panel, cx| {
                        panel.write_message(LONG_MESSAGE, window, cx)
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "amended", |window, cx| {
            framed_on(
                fixtures::amended_projects(cx),
                TARKKA,
                untouched,
                window,
                cx,
            )
        }),
        mock_window::mock("project", "amending_a_pushed_commit", |window, cx| {
            let pushed = fixtures::changed_projects(
                |changes| changes.commits.iter_mut().for_each(|it| it.pushed = true),
                cx,
            );
            framed_on(
                pushed,
                TARKKA,
                |view, window, cx| {
                    view.start_amend(window, cx);
                    let panel = view.changes_panel.clone();
                    panel.update(cx, |panel, cx| {
                        panel.show_rewrite_warning(Rewrite::Amend, window, cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tree_layout", |window, cx| {
            framed_panel(
                |panel, _, cx| panel.set_layout(FileLayout::Tree, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "symbol_layout", |window, cx| {
            framed(
                |view, _, cx| {
                    let panel = view.changes_panel.clone();
                    panel.update(cx, |panel, cx| panel.set_layout(FileLayout::Symbols, cx));
                    // Once the view hears of the layout, which takes back any symbol picked.
                    let main_view = view.main_view.clone();
                    cx.defer(move |cx| {
                        main_view.update(cx, |main_view, cx| main_view.select_symbol(1, cx))
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "no_changes", |window, cx| {
            reading(fixtures::clean_projects(), window, cx)
        }),
        mock_window::mock("project", "loading", |window, cx| {
            reading(fixtures::loading_projects(cx), window, cx)
        }),
        mock_window::mock("project", "read_failed", |window, cx| {
            reading(fixtures::failing_projects(FailingRead::Changes), window, cx)
        }),
        mock_window::fixed("project", "read_failed_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            reading(fixtures::failing_projects(FailingRead::Changes), window, cx)
        }),
        mock_window::mock("project", "file_failed", |window, cx| {
            reading(
                fixtures::failing_projects(FailingRead::Versions),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "changes_folded", |window, cx| {
            framed_main(
                |main_view, _, cx| main_view.select_uncommitted(5, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "file_mode", |window, cx| {
            framed(
                |view, _, cx| {
                    (view.main_view)
                        .update(cx, |main_view, cx| main_view.select_uncommitted(5, cx));
                    view.set_editor_mode(Mode::File, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "plain_mode", |window, cx| {
            framed(
                |view, _, cx| view.set_editor_mode(Mode::Plain, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "unsaved", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            framed_main(
                |main_view, window, cx| main_view.type_when_open("// TODO: ", window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs", |window, cx| {
            framed(|view, _, cx| open_tabs(view, 4, 1, cx), window, cx)
        }),
        mock_window::mock("project", "tabs_overflowing", |window, cx| {
            framed(|view, _, cx| open_tabs(view, usize::MAX, 0, cx), window, cx)
        }),
        mock_window::mock("project", "tab_menu", |window, cx| {
            framed(
                |view, window, cx| {
                    open_tabs(view, 4, 1, cx);
                    show_tab_menu(view, 1, at(window, 440., 56.), Some(1), window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "close_unsaved", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            framed(
                |view, window, cx| {
                    open_tabs(view, 4, 2, cx);
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.ask_to_close(&[2], &[2], window, cx)
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "close_unsaved_several", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            framed(
                |view, window, cx| {
                    open_tabs(view, 4, 0, cx);
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.ask_to_close(&[1, 2], &[1, 2, 3], window, cx)
                    });
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs_preview", |window, cx| {
            TABS.set(TabsMode::Preview, cx);
            framed_main(
                |main_view, _, cx| {
                    for index in 0..2 {
                        main_view.select_uncommitted(index, cx);
                        main_view.keep_tab(index, cx);
                    }
                    main_view.select_uncommitted(2, cx);
                    main_view.select_uncommitted(3, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "tabs_without_path_row", |window, cx| {
            PATH_ROW.set(false, cx);
            framed(|view, _, cx| open_tabs(view, 4, 1, cx), window, cx)
        }),
        mock_window::mock("project", "tabs_off", |window, cx| {
            TABS.set(TabsMode::Off, cx);
            framed(|view, _, cx| open_tabs(view, 4, 1, cx), window, cx)
        }),
        mock_window::mock("project", "tab_of_another_kind", |window, cx| {
            framed(
                |view, _, cx| {
                    open_tabs(view, 2, 0, cx);
                    open_log(view, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("project", "split_right", |window, cx| {
            framed(
                |view, window, cx| split_log(view, false, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "split_down", |window, cx| {
            framed(
                |view, window, cx| split_log(view, true, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "split_terminal", |window, cx| {
            framed(split_terminal, window, cx)
        }),
        // The menu once split, on a tab of the half used last, which has two.
        mock_window::mock("project", "split_tab_menu", |window, cx| {
            framed(
                |view, window, cx| {
                    split_log(view, false, window, cx);
                    let first = FileKey {
                        source: Source::Uncommitted,
                        path: view.worktree.changes(cx).uncommitted[0].path.clone(),
                    };
                    (view.main_view).update(cx, |main_view, _| {
                        main_view.use_half_with(&TabId::File(first))
                    });
                    show_tab_menu(view, 1, at(window, 520., 56.), Some(4), window, cx);
                },
                window,
                cx,
            )
        }),
        // The menu once split, on the log, which is alone in its half. Moving it joins the
        // halves.
        mock_window::mock("project", "split_tab_menu_alone", |window, cx| {
            framed(
                |view, window, cx| {
                    split_log(view, false, window, cx);
                    show_tab_menu(view, 0, at(window, 1240., 56.), Some(4), window, cx);
                },
                window,
                cx,
            )
        }),
        // A tab dragged to the right edge of the main view lights the half dropping it would make.
        mock_window::mock("project", "split_zone", |window, cx| {
            framed(
                |view, _, cx| {
                    open_tabs(view, 3, 1, cx);
                    (view.main_view)
                        .update(cx, |main_view, _| main_view.show_split_zone(Side::Right));
                },
                window,
                cx,
            )
        }),
        // A lone tab has nothing to split from.
        mock_window::mock("project", "tab_menu_alone", |window, cx| {
            framed(
                |view, window, cx| show_tab_menu(view, 0, at(window, 440., 56.), None, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "renamed_and_conflicted", |window, cx| {
            mock_window::tarkka(Some(HARBOR), window, cx).into()
        }),
        // Pull pressed on a branch that has diverged. Rebase can't start over uncommitted files.
        mock_window::mock("project", "pull_menu", |window, cx| {
            framed_panel(|panel, _, cx| panel.show_pull_menu(Some(0), cx), window, cx)
        }),
        // A pull that rebases stopped on a conflict. Abort stands where Pull was, and the commit
        // box continues the rebase with the commit's own message.
        mock_window::mock("project", "rebase_stopped", |window, cx| {
            framed_on(
                fixtures::rebasing_projects(cx),
                HARBOR,
                untouched,
                window,
                cx,
            )
        }),
        mock_window::mock("project", "rebase_stopped_narrowest", |window, cx| {
            framed_on(
                fixtures::rebasing_projects(cx),
                HARBOR,
                |view, _, cx| view.set_panel_width(NARROWEST, cx),
                window,
                cx,
            )
        }),
        mock_window::fixed("project", "rebase_stopped_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed_on(
                fixtures::rebasing_projects(cx),
                HARBOR,
                untouched,
                window,
                cx,
            )
        }),
        // Abort pressed once, which asks before it aborts.
        mock_window::mock("project", "abort_armed", |window, cx| {
            let arm = |view: &mut ProjectView, _: &mut Window, cx: &mut Context<ProjectView>| {
                (view.changes_panel).update(cx, |panel, cx| panel.arm_abort(cx))
            };
            framed_on(fixtures::rebasing_projects(cx), HARBOR, arm, window, cx)
        }),
        // Aborted, which shows on the button for a moment before Pull is back.
        mock_window::mock("project", "aborted", |window, cx| {
            framed(
                |view, _, cx| {
                    let aborted = Notice::done("Aborted", Origin::Git);
                    view.show_lasting(Control::Abort, aborted, cx)
                },
                window,
                cx,
            )
        }),
        // The last conflict in the file settled, so it can be marked resolved.
        mock_window::mock("project", "no_conflicts_left", |window, cx| {
            let setup = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<MainView>| {
                main_view.settle_when_open(false, cx)
            };
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                in_main_view(setup),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "merge_settled", |window, cx| {
            framed_on(
                fixtures::merge_settled_projects(cx),
                TARKKA,
                untouched,
                window,
                cx,
            )
        }),
        // Marked resolved, which staged it. The same spot leads to the next conflicted file.
        mock_window::mock("project", "marked_resolved", |window, cx| {
            let setup = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<MainView>| {
                main_view.settle_when_open(true, cx)
            };
            framed_on(
                fixtures::projects(cx),
                HARBOR,
                in_main_view(setup),
                window,
                cx,
            )
        }),
        mock_window::mock("project", "deleted_on_theirs", |window, cx| {
            deleted_side(false, DELETED_ON_THEIRS, None, window, cx)
        }),
        mock_window::fixed("project", "deleted_on_theirs_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            deleted_side(false, DELETED_ON_THEIRS, None, window, cx)
        }),
        mock_window::mock("project", "deleted_on_theirs_inline", |window, cx| {
            CONFLICT_LAYOUT.set(ConflictLayout::Inline, cx);
            deleted_side(false, DELETED_ON_THEIRS, None, window, cx)
        }),
        // Delete asks, since the file has edits that aren't saved.
        mock_window::mock("project", "deleted_on_theirs_asking", |window, cx| {
            SAVE.set(SaveMode::Manual, cx);
            let ask = |main_view: &mut MainView, window: &mut Window, cx: &mut Context<_>| {
                main_view.type_when_open("// Still needed by the zoom slider.\n", window, cx);
                main_view.settle_deleted_when_open(Settle::PressDelete, cx);
            };
            deleted_side(false, DELETED_ON_THEIRS, Some(ask), window, cx)
        }),
        // Kept, which leaves it the same as HEAD, so it leaves the list, on to the next conflict.
        mock_window::mock("project", "deleted_on_theirs_kept", |window, cx| {
            let keep = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<_>| {
                main_view.settle_deleted_when_open(Settle::Keep, cx)
            };
            deleted_side(false, DELETED_ON_THEIRS, Some(keep), window, cx)
        }),
        // Deleted at once, with nothing to lose, on to the next conflict.
        mock_window::mock("project", "deleted_on_theirs_deleted", |window, cx| {
            let delete = |main_view: &mut MainView, _: &mut Window, cx: &mut Context<_>| {
                main_view.settle_deleted_when_open(Settle::PressDelete, cx)
            };
            deleted_side(false, DELETED_ON_THEIRS, Some(delete), window, cx)
        }),
        mock_window::mock("project", "deleted_on_ours", |window, cx| {
            deleted_side(false, DELETED_ON_OURS, None, window, cx)
        }),
        // A rebase names the commit it replays by its short SHA.
        mock_window::mock("project", "deleted_in_rebase", |window, cx| {
            deleted_side(true, DELETED_ON_THEIRS, None, window, cx)
        }),
        mock_window::fixed("project", "some_staged_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(untouched, window, cx)
        }),
        mock_window::mock("files_panel", "calm", |window, cx| {
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::mock("files_panel", "filtered", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_panel(Panel::Files, cx);
                    (view.files_panel).update(cx, |panel, cx| panel.set_file_filter("palette", cx));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "collapsed", |window, cx| {
            framed(
                |view, _, cx| {
                    view.show_panel(Panel::Files, cx);
                    // Once the panel hears of the open file, which unfolds the folders to it.
                    let panel = view.files_panel.clone();
                    cx.defer(move |cx| panel.update(cx, |panel, cx| panel.fold_all(cx)));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "mono", |window, cx| {
            ICONS.set(FileIcons::Mono, cx);
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::fixed("files_panel", "dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(|view, _, cx| view.show_panel(Panel::Files, cx), window, cx)
        }),
        mock_window::mock("files_panel", "new_file", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", false, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_taken", |window, cx| {
            framed(
                |view, window, cx| {
                    let open = (view.main_view.read(cx))
                        .selected_uncommitted()
                        .and_then(|path| path.file_name());
                    let name = open.map(|name| name.to_string_lossy().into_owned());
                    new_file_named(view, &name.unwrap_or_default(), true, window, cx)
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_refused", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "../outside.rs", true, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_created", |window, cx| {
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", true, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "menu_on_folder", |window, cx| {
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 190., 182.);
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu("crates", true, at, Some(0), window, cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "menu_on_file", |window, cx| {
            framed(
                |view, window, cx| {
                    view.show_panel(Panel::Files, cx);
                    let at = at(window, 240., 362.);
                    let path = "crates/components/src/palette.rs";
                    (view.files_panel).update(cx, |panel, cx| {
                        panel.show_tree_menu(path, false, at, None, window, cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("files_panel", "new_file_from_menu", |window, cx| {
            framed(
                |view, window, cx| view.new_file_in("crates/theme/src".into(), window, cx),
                window,
                cx,
            )
        }),
        mock_window::fixed("files_panel", "new_file_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            framed(
                |view, window, cx| new_file_named(view, "palette_rows.rs", false, window, cx),
                window,
                cx,
            )
        }),
    ]
}

/// Starts naming a new file `name` in the open file's folder, as Ctrl N and typing do, and
/// presses Enter once it's typed if `create`.
fn new_file_named(
    view: &mut ProjectView,
    name: &str,
    create: bool,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    view.new_file(window, cx);
    (view.files_panel).update(cx, |panel, cx| match create {
        true => panel.create_new_file(name, window, cx),
        false => panel.name_new_file(name, cx),
    });
}

/// Harbor's window with the merge, or with `rebase` the rebase, stopped on files one side
/// deleted, showing the one at `path`, with its view set up by `setup`.
fn deleted_side(
    rebase: bool,
    path: &'static str,
    setup: Option<fn(&mut MainView, &mut Window, &mut Context<MainView>)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tarkka = mock_window::tarkka_on(
        fixtures::deleted_side_projects(rebase, cx),
        Some(HARBOR),
        window,
        cx,
    );
    let view = tarkka
        .read(cx)
        .project_view()
        .expect("the window opens on a project");
    let main_view = view.read(cx).main_view.clone();
    main_view.update(cx, |main_view, cx| {
        main_view.select_uncommitted_path(std::path::Path::new(path), cx);
        if let Some(setup) = setup {
            setup(main_view, window, cx);
        }
    });
    tarkka.into()
}

/// The tarkka project's window on `projects`, which it reads its changes from as the app does.
fn reading(projects: Projects, window: &mut Window, cx: &mut App) -> AnyView {
    // A failed read posts a toast, whose timer drains on the notices' clock.
    Notices::global(cx).update(cx, |notices, _| notices.as_of = Some(fixtures::as_of()));
    mock_window::tarkka_on(projects, Some(TARKKA), window, cx).into()
}

/// The point `x`, `y` in the window, in dp.
fn at(window: &Window, x: f32, y: f32) -> gpui::Point<gpui::Pixels> {
    let rem = window.rem_size();
    gpui::point(theme::dp(x).to_pixels(rem), theme::dp(y).to_pixels(rem))
}

fn untouched(_: &mut ProjectView, _: &mut Window, _: &mut Context<ProjectView>) {}

/// Opens up to `count` uncommitted files each in a tab, and with `usize::MAX` every commit's files
/// too, then selects the `selected`th uncommitted one.
fn open_tabs(view: &mut ProjectView, count: usize, selected: usize, cx: &mut Context<ProjectView>) {
    let changes = view.worktree.changes(cx);
    (view.main_view).update(cx, |main_view, cx| {
        for index in 0..changes.uncommitted.len().min(count) {
            main_view.select_uncommitted(index, cx);
        }
        if count == usize::MAX {
            for commit in changes.commits.iter() {
                for file in commit.files.iter() {
                    let source = Source::Commit(commit.sha.clone());
                    let path = file.path.clone();
                    main_view.select(FileKey { source, path }, None, cx);
                }
            }
        }
        main_view.select_uncommitted(selected, cx);
    });
}

/// Opens three uncommitted files and the log, then moves the log into a half of its own, right
/// of the files or below them.
fn split_log(
    view: &mut ProjectView,
    down: bool,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    open_tabs(view, 3, 1, cx);
    open_log(view, cx);
    let side = if down { Side::Bottom } else { Side::Right };
    (view.main_view).update(cx, |main_view, cx| main_view.split_tab(3, side, window, cx));
}

/// Runs `cargo run` as the sample's tarkka configuration and opens its log.
fn open_log(view: &mut ProjectView, cx: &mut Context<ProjectView>) {
    crate::terminal::mocks::sample_run("cargo run", cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.show_run_log(model::RunKind::Project, "tarkka", cx)
    });
}

/// Opens three uncommitted files, then a terminal on the sample shell with a command typed, and
/// moves the terminal into a half of its own right of the files.
fn split_terminal(view: &mut ProjectView, window: &mut Window, cx: &mut Context<ProjectView>) {
    open_tabs(view, 3, 1, cx);
    let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
    Terminals::set_global(terminals, cx);
    (view.main_view).update(cx, |main_view, cx| {
        main_view.open_terminal(window, cx);
        let terminal = main_view
            .shown_terminal(cx)
            .expect("the sample shell is available");
        terminal.update(cx, |terminal, cx| {
            terminal.write(b"cargo test palette\r", cx)
        });
        main_view.split_tab(3, Side::Right, window, cx);
    });
}

/// [`MainView::show_tab_menu`], from the view the main view is in.
fn show_tab_menu(
    view: &mut ProjectView,
    index: usize,
    at: gpui::Point<gpui::Pixels>,
    highlighted: Option<usize>,
    window: &mut Window,
    cx: &mut Context<ProjectView>,
) {
    (view.main_view).update(cx, |main_view, cx| {
        main_view.show_tab_menu(index, at, highlighted, window, cx)
    });
}

/// The tarkka project's window on the sample changes, with its view set up by `setup`.
fn framed(
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(fixtures::projects(cx), TARKKA, setup, window, cx)
}

/// [`framed`] with tarkka's sample stashes, and its uncommitted files as `uncommitted` leaves
/// them.
fn stashed(
    uncommitted: fn(&mut Vec<FileChange>),
    setup: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let projects = fixtures::stashed_projects(uncommitted, cx);
    framed_on(projects, TARKKA, setup, window, cx)
}

/// [`framed`] with what `files` picks of tarkka's uncommitted files just discarded.
fn discarded(files: fn(&FileChange) -> bool, window: &mut Window, cx: &mut App) -> AnyView {
    let projects = fixtures::discarded_projects(files, cx);
    framed_on(projects, TARKKA, untouched, window, cx)
}

/// [`framed`] with its Changes panel set up by `setup`.
fn framed_panel(
    setup: fn(&mut ChangesPanel, &mut Window, &mut Context<ChangesPanel>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let in_panel = move |view: &mut ProjectView, window: &mut Window, cx: &mut Context<_>| {
        (view.changes_panel).update(cx, |panel, cx| setup(panel, window, cx))
    };
    framed_on(fixtures::projects(cx), TARKKA, in_panel, window, cx)
}

/// [`framed`] with its main view set up by `setup`.
fn framed_main(
    setup: fn(&mut MainView, &mut Window, &mut Context<MainView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(
        fixtures::projects(cx),
        TARKKA,
        in_main_view(setup),
        window,
        cx,
    )
}

/// `setup` for the main view, as a setup for the view it's in.
fn in_main_view(
    setup: fn(&mut MainView, &mut Window, &mut Context<MainView>),
) -> impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>) {
    move |view, window, cx| {
        (view.main_view).update(cx, |main_view, cx| setup(main_view, window, cx))
    }
}

/// [`framed`] on `projects`, a variation on the samples, showing `project`.
fn framed_on(
    projects: Projects,
    project: ProjectId,
    setup: impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tarkka = mock_window::tarkka_on(projects, Some(project), window, cx);
    let view = tarkka
        .read(cx)
        .project_view()
        .expect("the window opens on a project");
    view.update(cx, |view, cx| setup(view, window, cx));
    tarkka.into()
}
