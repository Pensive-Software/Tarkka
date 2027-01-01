//! The Changes panel's mocks, drawn without the window around it, and what they do to it.

use std::path::{Path, PathBuf};

use gpui::{AnyView, App, Context, Entity, Pixels, Point, Window, div, prelude::*};
use mock::Mock;
use model::{
    Changes, ConflictSide, Earlier, FileKey, GitBackend as _, GitWork, InProgress, Notice,
    Operation, Origin, ProjectId, Projects, Source, Trust,
    fixtures::{self, BranchCommit, CONFLICTED_SAMPLE, DOTFILES, FakeGit, HARBOR, TARKKA},
    skipped_conflicted,
};
use settings::Scope;
use theme::{ActiveTheme, Dp, dp};

use super::{
    ChangesPanel,
    header::PullMenu,
    hovered::{Hovered, PathTip},
};
use crate::{
    PANEL,
    changed_files::FileLayout,
    mock_window,
    popover::PopoverHost as _,
    project::{Control, StashVerb, mocks::at, rail::NARROWEST},
    root::Tarkka,
};

/// Git's refusal of a push the remote is ahead of.
const PUSH_REJECTED: &str = "`git push --quiet` failed in ~/Projects/tarkka: \
    ! [rejected] feat/command-palette -> feat/command-palette (fetch first)";

/// A commit message with a title and a description, both longer than the commit box is wide.
const LONG_MESSAGE: &str = "fix: keep the tooltip inside the window when its button sits against \
    the right edge\n\nIt was placed before its width was known.";

impl ChangesPanel {
    fn show_failure(&mut self, control: Control, error: &str, cx: &mut Context<Self>) {
        let error = anyhow::anyhow!(error.to_owned());
        let failed = control.work().expect("the control runs Git").failed();
        self.show_lasting(control, Notice::failed(failed, Origin::Git, &error), cx);
    }

    fn show_done(&mut self, control: Control, cx: &mut Context<Self>) {
        let done = control.work().expect("the control runs Git").done();
        self.show_lasting(control, Notice::done(done, Origin::Git), cx);
    }

    fn show_running(&mut self, control: Control, cx: &mut Context<Self>) {
        let work = control.work().expect("the control runs Git");
        let operation = Operation::git(&self.worktree.path, work);
        (self.worktree.projects).update(cx, |projects, _| projects.show_running(operation));
        cx.notify();
    }

    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        self.notice.update(cx, |notices, cx| {
            notices.show_lasting(control, notice);
            cx.notify();
        });
    }

    fn show_pull_menu(
        &mut self,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popover(PullMenu, window, cx);
        self.pull_menu.highlight(highlighted);
    }

    pub fn write_message(
        &mut self,
        message: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.message
            .update(cx, |input, cx| input.set_text(message, cx));
        self.focus_message(window, cx);
    }

    fn search_for(&mut self, text: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_search(window, cx);
        let search = self.search.as_ref().expect("the search is open");
        (search.input).update(cx, |input, cx| input.set_text(text, cx));
    }

    pub fn show_path(&mut self, path: &str, cx: &mut Context<Self>) {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.into(),
        };
        let path = PathTip::Shown;
        self.hovered.set(Hovered::File { key, path });
        cx.notify();
    }

    pub fn show_file_menu(
        &mut self,
        path: &str,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_menu(path.into(), position, window, cx);
        self.menu.highlight(highlighted);
    }
}

pub(in crate::project) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::website("discard", discarded_files),
        mock("nothing_staged", |window, cx| {
            sample(|panel, _, cx| panel.set_all_staged(false, cx), window, cx)
        }),
        mock("uncommitted_folded_narrowest", |window, cx| {
            let fold = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.set_uncommitted_open(false, cx)
            };
            panel(fixtures::projects(cx), TARKKA, NARROWEST, fold, window, cx)
        }),
        mock("commit_open", |window, cx| {
            sample(
                |panel, _, cx| panel.toggle_commit("5e35ea9".into(), cx),
                window,
                cx,
            )
        }),
        // Its description was wrapped when it was written, wider than the panel.
        mock("wrapped_description_narrowest", |window, cx| {
            let open = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.toggle_commit("6284693".into(), cx)
            };
            panel(fixtures::projects(cx), TARKKA, NARROWEST, open, window, cx)
        }),
        mock("earlier_expanded", |window, cx| {
            sample(|panel, _, cx| panel.set_expanded(true, cx), window, cx)
        }),
        mock("searching", |window, cx| {
            let search = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.search_for("feat palette", window, cx)
            };
            sample(search, window, cx)
        }),
        mock("searching_commit_open_narrowest", |window, cx| {
            let search = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.search_for("palette", window, cx);
                panel.toggle_commit("5e35ea9".into(), cx);
            };
            panel(
                fixtures::projects(cx),
                TARKKA,
                NARROWEST,
                search,
                window,
                cx,
            )
        }),
        mock("searching_finds_nothing", |window, cx| {
            let search = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.search_for("timetable", window, cx)
            };
            sample(search, window, cx)
        }),
        mock("commit_menu", |window, cx| {
            let menu = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.open_commit_menu("5e35ea9".into(), at(window, 120., 350.), window, cx);
                panel.menu.highlight(Some(3));
            };
            sample(menu, window, cx)
        }),
        mock("long_main_folded", |window, cx| {
            let projects = fixtures::long_main_projects(cx);
            panel(projects, TARKKA, PANEL, |_, _, _| {}, window, cx)
        }),
        mock("long_main_expanded", |window, cx| {
            let expand = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.set_expanded(true, cx)
            };
            let projects = fixtures::long_main_projects(cx);
            panel(projects, TARKKA, PANEL, expand, window, cx)
        }),
        mock("tree_layout", |window, cx| {
            FileLayout::Tree.show_in(Scope::Everywhere, cx);
            sample(|_, _, _| {}, window, cx)
        }),
        mock("hovering_a_file", |window, cx| {
            sample(
                |panel, _, cx| panel.show_path("crates/components/src/palette/row.rs", cx),
                window,
                cx,
            )
        }),
        mock("file_menu", |window, cx| {
            mock_window::set_file_manager(cx);
            let open = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                let path = "crates/components/src/palette.rs";
                panel.show_file_menu(path, at(window, 150., 106.), Some(0), window, cx)
            };
            sample(open, window, cx)
        }),
        mock("syncing", |window, cx| {
            let sync = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.show_running(Control::Fetch, cx);
                panel.show_running(Control::Push, cx);
            };
            sample(sync, window, cx)
        }),
        mock("pushed", |window, cx| {
            sample(
                |panel, _, cx| panel.show_done(Control::Push, cx),
                window,
                cx,
            )
        }),
        mock("pull_and_push_failed", |window, cx| {
            let fail = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let error = "`git pull --ff-only --quiet` failed in ~/Projects/tarkka: \
                    fatal: Not possible to fast-forward, aborting.";
                panel.show_failure(Control::Pull, error, cx);
                panel.show_failure(Control::Push, PUSH_REJECTED, cx);
            };
            sample(fail, window, cx)
        }),
        // Pull pressed on a branch that has diverged. Rebase can't start over uncommitted files.
        mock("pull_menu", |window, cx| {
            let open = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.show_pull_menu(Some(0), window, cx)
            };
            sample(open, window, cx)
        }),
        mock("commit_failed", |window, cx| {
            let fail = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let error = "`git commit -q --file=-` failed in ~/Projects/tarkka: \
                    Author identity unknown";
                panel.show_failure(Control::Commit, error, cx)
            };
            sample(fail, window, cx)
        }),
        mock("amending", |window, cx| {
            let amend = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.start_amend(window, cx);
            };
            sample(amend, window, cx)
        }),
        // The longest label, which leaves no room for the button's shortcut.
        mock("amending_narrowest", |window, cx| {
            let amend = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.start_amend(window, cx);
            };
            panel(fixtures::projects(cx), TARKKA, NARROWEST, amend, window, cx)
        }),
        mock("long_message_narrowest", |window, cx| {
            let write = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.write_message(LONG_MESSAGE, window, cx)
            };
            panel(fixtures::projects(cx), TARKKA, NARROWEST, write, window, cx)
        }),
        mock("amended", |window, cx| {
            let amended = fixtures::amended_projects(cx);
            panel(amended, TARKKA, PANEL, |_, _, _| {}, window, cx)
        }),
        mock("reverted", |window, cx| {
            let reverted = fixtures::reverted_projects(false, cx);
            panel(reverted, DOTFILES, PANEL, offer_revert_message, window, cx)
        }),
        mock("revert_conflicted", |window, cx| {
            let reverted = fixtures::reverted_projects(true, cx);
            panel(reverted, DOTFILES, PANEL, offer_revert_message, window, cx)
        }),
        mock("revert_refused", |window, cx| {
            let refuse = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let error = "root.rs has edits of yours. Commit or stash them, then revert \
                    5e35ea9 again. Nothing was changed.";
                panel.reverting = Some("5e35ea9".into());
                panel.show_failure(Control::Revert, error, cx)
            };
            sample(refuse, window, cx)
        }),
        mock("nothing_to_stash", |window, cx| {
            let stash = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.show_lasting(Control::Stash, Notice::hint("Nothing to stash"), cx)
            };
            panel(fixtures::clean_projects(), TARKKA, PANEL, stash, window, cx)
        }),
        mock("stash_pop_refused", |window, cx| {
            let refuse = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let error = "`git stash apply --quiet 57a5c0de1` failed in ~/Projects/tarkka: \
                    error: Your local changes to the following files would be overwritten by \
                    merge: crates/components/src/palette.rs";
                panel.show_failure(Control::Stashed(StashVerb::Pop), error, cx)
            };
            let stashed = fixtures::stashed_projects(|_| {}, cx);
            panel(stashed, TARKKA, PANEL, refuse, window, cx)
        }),
        mock("merge_settled", |window, cx| {
            let settled = fixtures::merge_settled_projects(cx);
            panel(settled, TARKKA, PANEL, |_, _, _| {}, window, cx)
        }),
        mock("cherry_pick_settled", |window, cx| {
            let take = |git: &FakeGit, root: &Path| take_side(git, root, ConflictSide::Theirs);
            let settled = fixtures::cherry_picking_projects(take, cx);
            panel(settled, DOTFILES, PANEL, |_, _, _| {}, window, cx)
        }),
        // A hook wants another message, which is typed.
        mock("cherry_pick_refused", |window, cx| {
            let refuse = |panel: &mut ChangesPanel, window: &mut Window, cx: &mut Context<_>| {
                panel.write_message("Set up for work, for #42", window, cx);
                let error = anyhow::anyhow!(
                    "`git commit -q --allow-empty --cleanup=whitespace --file=-` failed in \
                     ~/dotfiles: say which issue it's for"
                );
                let failed = GitWork::ContinueCherryPick.failed();
                let notice = Notice::failed(failed, Origin::Git, &error);
                panel.show_lasting(Control::Commit, notice, cx)
            };
            let take = |git: &FakeGit, root: &Path| take_side(git, root, ConflictSide::Theirs);
            let settled = fixtures::cherry_picking_projects(take, cx);
            panel(settled, DOTFILES, PANEL, refuse, window, cx)
        }),
        mock("cherry_pick_next", |window, cx| {
            let next = fixtures::picking_two_projects(commit_first, cx);
            panel(next, DOTFILES, PANEL, |_, _, _| {}, window, cx)
        }),
        // The next adds a file that's there untracked, so Git was refused it.
        mock("cherry_pick_refused_partway", |window, cx| {
            let refuse = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let error = anyhow::anyhow!(
                    "`git cherry-pick --continue` failed in ~/dotfiles: error: The following \
                     untracked working tree files would be overwritten by merge:\n\tstarship.toml\n\
                     Please move or remove them before you merge.\nAborting\nfatal: cherry-pick \
                     failed\n\nThe commits before 9c70001 are done. To go on, run `git cherry-pick \
                     9c70001 && git cherry-pick --continue` in a terminal. `--continue` on its own \
                     would leave 9c70001 out."
                );
                let failed = GitWork::ContinueCherryPick.failed();
                let notice = Notice::failed(failed, Origin::Git, &error);
                panel.show_lasting(Control::Commit, notice, cx)
            };
            let prompt = BranchCommit {
                message: "Add a prompt",
                files: vec![("starship.toml", "add_newline = false\n".to_owned())],
            };
            let stop = |git: &FakeGit, root: &Path| {
                git.write_file(root, Path::new("starship.toml"), b"format = '$all'\n")
                    .expect("nothing has it");
                settle_first(git, root);
                let message = "Keep more history in tmux";
                let refused = git.continue_cherry_pick(root, Trust::Trusted, message);
                refused.expect_err("its file is in the way");
            };
            let refused = fixtures::picking_and_then_projects(prompt, stop, cx);
            panel(refused, DOTFILES, PANEL, refuse, window, cx)
        }),
        mock("cherry_pick_of_nothing_with_more", |window, cx| {
            let take = |git: &FakeGit, root: &Path| take_side(git, root, ConflictSide::Ours);
            let settled = fixtures::picking_two_projects(take, cx);
            panel(settled, DOTFILES, PANEL, |_, _, _| {}, window, cx)
        }),
        mock("cherry_pick_of_nothing", |window, cx| {
            let take = |git: &FakeGit, root: &Path| {
                commit_first(git, root);
                take_side(git, root, ConflictSide::Ours);
            };
            let settled = fixtures::picking_two_projects(take, cx);
            panel(settled, DOTFILES, PANEL, |_, _, _| {}, window, cx)
        }),
        // A merge asked not to commit, which stopped on no conflict.
        mock("merge_ready", |window, cx| {
            let ready = fixtures::in_progress_projects(|_| fixtures::merging_master(vec![]), cx);
            panel(ready, TARKKA, PANEL, |_, _, _| {}, window, cx)
        }),
        // A rebase stopped to edit a commit.
        mock("rebase_ready", |window, cx| {
            let rebasing = |_: &Changes| InProgress::Rebase(fixtures::rebasing());
            let ready = fixtures::in_progress_projects(rebasing, cx);
            panel(ready, TARKKA, PANEL, |_, _, _| {}, window, cx)
        }),
        // The pointer on a file that work-setup brought in, over one of the user's own, staged.
        mock("part_of_the_merge", |window, cx| {
            let stage = |git: &FakeGit, root: &Path| {
                let own = [".zshrc".into()];
                git.set_staged(root, Trust::Trusted, &own, true)
                    .expect("it's changed there")
            };
            let merging = fixtures::merging_projects_after(stage, cx);
            let point = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                panel.show_path("Brewfile", cx)
            };
            panel(merging, DOTFILES, PANEL, point, window, cx)
        }),
        // The ring that stages everything pressed, with conflict markers left in two files.
        mock("conflicted_files_skipped", |window, cx| {
            let skip = |panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<_>| {
                let left = ["src/gui/layout.rs", CONFLICTED_SAMPLE].map(PathBuf::from);
                let skipped = skipped_conflicted(&left).expect("files are left");
                panel.show_lasting(Control::StageAll, skipped, cx)
            };
            panel(fixtures::projects(cx), HARBOR, PANEL, skip, window, cx)
        }),
        mock("rebase_stopped_narrowest", |window, cx| {
            let rebasing = fixtures::rebasing_projects(cx);
            panel(rebasing, HARBOR, NARROWEST, |_, _, _| {}, window, cx)
        }),
        // Abort pressed once, which asks before it aborts.
        mock("abort_armed", |window, cx| {
            let rebasing = fixtures::rebasing_projects(cx);
            panel(
                rebasing,
                HARBOR,
                PANEL,
                |panel, _, cx| panel.arm_abort(cx),
                window,
                cx,
            )
        }),
    ]
}

fn offer_revert_message(panel: &mut ChangesPanel, _: &mut Window, cx: &mut Context<ChangesPanel>) {
    let message = panel.revert_message(cx).expect("a commit is reverted");
    panel.offer_message(message, cx)
}

/// The timeline alone, without the branch over it or the commit box under it.
struct Files {
    panel: Entity<ChangesPanel>,
    /// Discards what the panel asks it to.
    _tarkka: Entity<Tarkka>,
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let alone = div()
            .relative()
            .size_full()
            .p_1()
            .bg(theme.colors.surface_panel)
            .text_color(theme.colors.text)
            .font_family(theme.fonts.ui.clone());
        self.panel.update(cx, |panel, cx| {
            panel.hovered.keep_while_drawn(window);
            let changes = panel.worktree.changes(cx);
            panel.update_timeline(&changes, window, cx);
            alone
                .child(panel.timeline(cx))
                .children(panel.changes_menu(cx))
        })
    }
}

fn discarded_files(window: &mut Window, cx: &mut App) -> AnyView {
    let projects = fixtures::discarded_projects(|file| file.name() == "palette.rs", cx);
    let tarkka = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    let view = (tarkka.read(cx).project_view()).expect("the window opens on a project");
    let panel = view.read(cx).changes_panel.clone();
    cx.new(|_| Files {
        panel,
        _tarkka: tarkka,
    })
    .into()
}

/// Settles every conflict at `root` to `side`.
fn take_side(git: &FakeGit, root: &Path, side: ConflictSide) {
    let changes = git.changes(root, Trust::Trusted, Earlier::up_to(0), None);
    let stopped = changes.expect("it's a sample").in_progress;
    for path in stopped.expect("it conflicts").conflicted() {
        git.take_side(root, Trust::Trusted, path, side)
            .expect("it conflicts");
    }
}

/// Settles and commits the first of the commits being copied at `root`, which stops at the next.
fn commit_first(git: &FakeGit, root: &Path) {
    settle_first(git, root);
    git.continue_cherry_pick(root, Trust::Trusted, "Keep more history in tmux")
        .expect("it's settled");
}

fn settle_first(git: &FakeGit, root: &Path) {
    let (path, trusted) = (Path::new("tmux.conf"), Trust::Trusted);
    let both = b"set -g mouse on\nset -g history-limit 50000\n";
    git.write_file(root, path, both)
        .and_then(|()| git.set_staged(root, trusted, &[path.into()], true))
        .expect("it's there");
}

/// Leaves room on each side for the tooltips and menus that run past the panel.
fn mock(name: &'static str, build: fn(&mut Window, &mut App) -> AnyView) -> Mock {
    Mock::new("changes_panel", name, build).size(560., 800.)
}

fn sample(
    setup: fn(&mut ChangesPanel, &mut Window, &mut Context<ChangesPanel>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    panel(fixtures::projects(cx), TARKKA, PANEL, setup, window, cx)
}

fn panel(
    projects: Projects,
    project: ProjectId,
    width: Dp,
    setup: fn(&mut ChangesPanel, &mut Window, &mut Context<ChangesPanel>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tarkka = mock_window::tarkka_on(projects, Some(project), window, cx);
    let view = (tarkka.read(cx).project_view()).expect("the window opens on a project");
    let panel = view.read(cx).changes_panel.clone();
    panel.update(cx, |panel, cx| setup(panel, window, cx));
    let draw = move |_: &App| {
        // The window tells the panel which file is open, so it stays for as long.
        let _ = &tarkka;
        div()
            .flex()
            .h_full()
            .ml(dp(48.))
            .w(width)
            .child(panel.clone())
            .into_any_element()
    };
    mock_window::alone(draw, cx)
}
