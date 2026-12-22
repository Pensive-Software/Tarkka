//! The open project: the rail of panels, the branch timeline in the Changes panel, and the
//! selected file's diff beside them.

pub(crate) mod background_fetch;
pub(crate) mod base_branch;
mod changes_panel;
mod closed_terminals;
mod discard;
pub(crate) mod files_options;
mod files_panel;
mod main_view;
#[cfg(feature = "mocks")]
mod mocks;
mod rail;
mod shown_worktree;
pub(crate) mod tab_options;
mod trust_wanted;
pub(crate) mod worktree_folder;

use std::path::{Path, PathBuf};

use components::IconName;
use gpui::{
    AnyView, App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString,
    Subscription, Window, actions, div, prelude::*,
};
use model::{Checkout, FileKey, Load, Notice, ProjectId, Projects, Source};
#[cfg(feature = "mocks")]
use model::{Operation, Origin};
use strum::VariantArray;
use theme::Dp;

pub(crate) use self::main_view::{MainView, tabs::TabItem};
use self::{
    changes_panel::{ChangesEvent, ChangesPanel},
    files_panel::{FilesEvent, FilesPanel, new_file::NewFile},
    main_view::MainViewEvent,
    rail::{PanelRail, RailEvent},
    shown_worktree::ShownWorktree,
};
#[cfg(feature = "mocks")]
use crate::pull_requests::{self, Finder};
use crate::{control_notice::ControlNotice, editor::Mode, key_binding, rail_gear::GearClicked};

#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

actions!(project, [CopyPath, CommitStaged, FilterFiles, Disarm]);

#[cfg(feature = "mocks")]
pub(crate) use changes_panel::Rewrite;
pub(crate) use changes_panel::{DiscardVerb, StashVerb, merge_commits};
pub(crate) use trust_wanted::TrustWanted;

const CONTEXT: &str = "ProjectView";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("secondary-shift-c", CopyPath, Some(CONTEXT), cx),
        key_binding("secondary-enter", CommitStaged, Some(CONTEXT), cx),
        key_binding("secondary-p", FilterFiles, Some(CONTEXT), cx),
        key_binding("escape", Disarm, Some(CONTEXT), cx),
    ]);
    files_panel::new_file::bind_keys(cx);
}

/// How the Changes panel lays out files, for the uncommitted work and any commit that's open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum FileLayout {
    List,
    Tree,
    /// Each file with the functions, types and headings its hunks touch.
    Symbols,
}

impl FileLayout {
    /// The icon on its segment of the switcher.
    fn icon(self) -> IconName {
        match self {
            FileLayout::List => IconName::List,
            FileLayout::Tree => IconName::ListTree,
            FileLayout::Symbols => IconName::Braces,
        }
    }

    /// The name its segment's tooltip shows.
    fn label(self) -> &'static str {
        match self {
            FileLayout::List => "List",
            FileLayout::Tree => "Tree",
            FileLayout::Symbols => "Symbols",
        }
    }
}

/// What the panel beside the rail shows, in the rail's order. A project opens on the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, VariantArray)]
pub enum Panel {
    Files,
    Changes,
    PullRequests,
}

impl Panel {
    fn icon(self) -> IconName {
        match self {
            Panel::Changes => IconName::FolderGit2,
            Panel::Files => IconName::Files,
            Panel::PullRequests => IconName::GitPullRequest,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Panel::Changes => "Changes",
            Panel::Files => "Files",
            Panel::PullRequests => "Pull requests",
        }
    }

    fn index(self) -> usize {
        Panel::VARIANTS
            .iter()
            .position(|&panel| panel == self)
            .expect("every panel is listed")
    }
}

/// A control that can show a notice beside it, such as why it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Fetch,
    Pull,
    Push,
    /// Stands where Pull does while a merge or a rebase is left to finish.
    Abort,
    /// Continues a rebase too, while one is left to finish.
    Commit,
    Stash,
    /// The Stashed row's Pop, where what's done to any stash reports.
    Stashed(StashVerb),
    NewFile,
    /// A panel on the rail with nothing in it yet.
    Panel(Panel),
}

impl Control {
    fn name(self) -> &'static str {
        match self {
            Control::Fetch => "Fetch",
            Control::Pull => "Pull",
            Control::Push => "Push",
            Control::Abort => "Abort",
            Control::Commit => "Commit",
            Control::Stash => "Stash",
            Control::Stashed(verb) => verb.name(),
            Control::NewFile => "New file",
            Control::Panel(_) => "This panel",
        }
    }
}

pub struct ProjectView {
    /// What's read of it redraws the view when it changes.
    worktree: ShownWorktree,
    changes_panel: Entity<ChangesPanel>,
    files_panel: Entity<FilesPanel>,
    main_view: Entity<MainView>,
    /// The notices the rail and the panels share, one tooltip at a time between them, which mocks
    /// show as if a control had just been used.
    #[cfg(feature = "mocks")]
    notice: Entity<ControlNotice<Control>>,
    rail: Entity<PanelRail>,
    /// The page in place of the main view while Pull requests shows, once there are any.
    pull_requests: Option<AnyView>,
    focus_handle: FocusHandle,
    _subscriptions: [Subscription; 8],
}

impl ProjectView {
    /// The view on `project`'s worktree at `worktree`. Its changes are read the first time it's
    /// shown.
    pub fn new(
        projects: Entity<Projects>,
        project: ProjectId,
        worktree: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(test)]
        crate::test_support::check_whole_window();
        let focus_handle = cx.focus_handle();
        let notice = cx.new(|_| ControlNotice::default());
        let shown = ShownWorktree::new(projects.clone(), project, worktree.clone(), cx);
        let changes_panel =
            cx.new(|cx| ChangesPanel::new(shown.clone(), notice.clone(), focus_handle.clone(), cx));
        let files_panel =
            cx.new(|cx| FilesPanel::new(shown.clone(), notice.clone(), focus_handle.clone(), cx));
        let main_view = cx.new(|cx| MainView::new(shown.clone(), focus_handle.clone(), window, cx));
        let worktree_state = shown.state.clone();
        let read = worktree_state.read(cx).changes_load();
        if !matches!(read, Some(Load::Loading | Load::Ready(_))) {
            // A failure shows in place of the timeline, and Projects reports it.
            projects
                .update(cx, |projects, cx| {
                    projects.read_changes(worktree.clone(), cx)
                })
                .detach();
        }
        let changes_happened = cx.subscribe(&changes_panel, Self::follow_changes_panel);
        let files_happened = cx.subscribe_in(&files_panel, window, Self::follow_files_panel);
        let main_view_happened = cx.subscribe(&main_view, Self::follow_main_view);
        let changes_trust = cx.subscribe(&changes_panel, |_, _, wanted: &TrustWanted, cx| {
            cx.emit(wanted.clone())
        });
        let main_view_trust = cx.subscribe(&main_view, |_, _, wanted: &TrustWanted, cx| {
            cx.emit(wanted.clone())
        });
        let rail = cx.new(|cx| {
            let (changes, files) = (changes_panel.clone().into(), files_panel.clone().into());
            PanelRail::new(notice.clone(), changes, files, cx)
        });
        let rail_picked = cx.subscribe(&rail, |this, _, RailEvent::PanelPicked(panel), cx| {
            this.press_rail(*panel, cx)
        });
        let gear_clicked = cx.subscribe(&rail, |_, _, gear: &GearClicked, cx| {
            cx.emit(GearClicked {
                new_window: gear.new_window,
            })
        });
        if worktree_state.read(cx).files().is_none() {
            projects
                .update(cx, |projects, cx| projects.read_files(worktree.clone(), cx))
                .detach();
        }
        background_fetch::fetch(&projects, &worktree, cx);
        // Git may have changed while another app had focus, and the remotes while Tarkka was
        // away.
        let refocused = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                let worktree = this.worktree.path.clone();
                this.worktree.projects.update(cx, |projects, cx| {
                    projects.refresh(this.worktree.project, worktree.clone(), cx)
                });
                background_fetch::fetch(&this.worktree.projects, &worktree, cx);
            }
        });
        let mut view = Self {
            worktree: shown,
            changes_panel,
            files_panel,
            main_view,
            #[cfg(feature = "mocks")]
            notice,
            rail,
            pull_requests: None,
            focus_handle,
            _subscriptions: [
                refocused,
                changes_happened,
                files_happened,
                main_view_happened,
                changes_trust,
                main_view_trust,
                rail_picked,
                gear_clicked,
            ],
        };
        view.show_panel(Panel::VARIANTS[0], cx);
        view
    }

    pub(crate) fn worktree(&self) -> &Path {
        &self.worktree.path
    }

    /// The tabs beside the panel and the editor that shows them.
    pub(crate) fn main_view(&self) -> &Entity<MainView> {
        &self.main_view
    }

    /// Shows the pull requests `finder` has, and returns their page.
    #[cfg(feature = "mocks")]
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
    #[cfg(feature = "mocks")]
    pub fn show_not_wired(&mut self, control: Control, cx: &mut Context<Self>) {
        self.show_lasting(control, Notice::not_wired(control.name()), cx);
    }

    /// Shows that `control` failed with Git's `error`, as if it had just been used.
    #[cfg(feature = "mocks")]
    pub fn show_failure(&mut self, control: Control, error: &str, cx: &mut Context<Self>) {
        let error = anyhow::anyhow!(error.to_owned());
        let failed = control.work().expect("the control runs Git").failed();
        let notice = Notice::failed(failed, Origin::Git, &error);
        self.show_lasting(control, notice, cx);
    }

    /// Shows that Git did what `control` asked, as if it had just answered.
    #[cfg(feature = "mocks")]
    pub fn show_done(&mut self, control: Control, cx: &mut Context<Self>) {
        let done = control.work().expect("the control runs Git").done();
        self.show_lasting(control, Notice::done(done, Origin::Git), cx);
    }

    /// Shows `notice` on `control`, as if it had just been used.
    #[cfg(feature = "mocks")]
    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        self.notice.update(cx, |notices, cx| {
            notices.show_lasting(control, notice);
            cx.notify();
        });
    }

    /// Shows the Git command `control` starts running, as if it had just been used.
    #[cfg(feature = "mocks")]
    pub fn show_running(&mut self, control: Control, cx: &mut Context<Self>) {
        let work = control.work().expect("the control runs Git");
        let operation = Operation::git(&self.worktree.path, work);
        self.worktree
            .projects
            .update(cx, |projects, _| projects.show_running(operation));
        cx.notify();
    }

    /// Copies the path of the file row the pointer rests on in the Changes panel.
    fn copy_path(&mut self, _: &CopyPath, _window: &mut Window, cx: &mut Context<Self>) {
        if !(self.changes_panel).update(cx, |panel, cx| panel.copy_path(cx)) {
            cx.propagate();
        }
    }

    /// Lets go of the claims the last frame made, for a window that no longer draws this view.
    pub(crate) fn release_claims(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, _| panel.release_claims());
    }

    /// Fetches, pulls or pushes, as the palette does.
    pub(crate) fn sync(&mut self, control: Control, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.sync(control, cx));
    }

    /// Merges `branch` into the worktree's, as the palette does.
    pub(crate) fn merge(&mut self, branch: SharedString, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.merge(branch, cx));
    }

    /// Says the merge stopped on conflicts, as if it just had.
    #[cfg(feature = "mocks")]
    pub(crate) fn merge_stopped(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.merge_stopped(cx));
    }

    /// Aborts the merge or the rebase left to finish, as the palette does.
    pub(crate) fn abort(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.abort(cx));
    }

    /// Stashes every uncommitted change, as the palette does. The Changes panel shows, since its
    /// More button reports how it went.
    pub(crate) fn stash(&mut self, cx: &mut Context<Self>) {
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.stash(cx));
    }

    /// Pops, applies or drops the stash with `sha`, as the palette does.
    pub(crate) fn use_stash(&mut self, verb: StashVerb, sha: SharedString, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.use_stash(verb, sha, cx));
    }

    /// Starts amending the newest commit in the Changes panel, as the palette does.
    pub(crate) fn start_amend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.changes_panel).update(cx, |panel, cx| panel.start_amend(window, cx)) {
            self.show_panel(Panel::Changes, cx);
        }
    }

    /// Takes the newest commit off the branch, as the palette does.
    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.undo_last_commit(window, cx));
    }

    /// Commits from the Changes panel, as Ctrl Enter does anywhere in the view.
    fn commit_staged(&mut self, _: &CommitStaged, window: &mut Window, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.commit_staged(window, cx));
    }

    /// Shows the Changes panel with the commit message focused, as the palette's Commit does.
    pub(crate) fn focus_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.focus_message(window, cx));
    }

    /// The panel shown beside the rail.
    pub(crate) fn panel(&self, cx: &App) -> Panel {
        self.rail.read(cx).panel()
    }

    /// The width the panel's edge was dragged to, so a worktree opened in its place opens at it.
    pub(crate) fn panel_width(&self, cx: &App) -> Dp {
        self.rail.read(cx).panel_width()
    }

    pub(crate) fn set_panel_width(&mut self, width: Dp, cx: &mut Context<Self>) {
        self.rail.update(cx, |rail, _| rail.set_panel_width(width));
    }

    fn filter_files(&mut self, _: &FilterFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Files, cx);
        (self.files_panel).update(cx, |panel, cx| panel.focus_filter(window, cx));
    }

    /// Starts naming a new file in the open file's folder, or at the root when no file is open.
    pub(crate) fn new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = (self.main_view.read(cx))
            .selected_uncommitted()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.new_file_in(folder, window, cx);
    }

    /// Shows the Files panel with a row to name a new file in `folder`, relative to the root.
    fn new_file_in(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Files, cx);
        (self.files_panel).update(cx, |panel, cx| panel.new_file_in(folder, window, cx));
    }

    fn on_new_file(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        self.new_file(window, cx);
    }

    /// Shows `panel` beside the rail, or answers with a notice for one with nothing in it yet.
    pub fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match panel {
            Panel::Changes | Panel::Files => {
                self.rail.update(cx, |rail, cx| rail.show(panel, cx));
                if panel != Panel::Changes {
                    (self.changes_panel).update(cx, |panel, cx| panel.forget_hover(cx));
                }
                let mode = self.editor_mode(cx);
                (self.main_view).update(cx, |main_view, cx| {
                    main_view.follow_panel(panel == Panel::Changes, mode, cx)
                });
            }
            Panel::PullRequests if self.pull_requests.is_some() => {
                self.rail.update(cx, |rail, cx| rail.show(panel, cx));
                (self.changes_panel).update(cx, |panel, cx| panel.forget_hover(cx));
                cx.notify();
            }
            Panel::PullRequests => self
                .rail
                .update(cx, |rail, cx| rail.answer_unwired(panel, cx)),
        }
    }

    /// Shows `panel`, as clicking it on the rail does. Changes also brings the main view back on
    /// the first change after the user closed every tab.
    fn press_rail(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel == Panel::Changes {
            (self.main_view).update(cx, |main_view, _| main_view.stop_being_emptied());
        }
        self.show_panel(panel, cx);
    }

    /// How the shown panel shows files in the editor. Each panel keeps its own.
    fn editor_mode(&self, cx: &App) -> Mode {
        match self.panel(cx) {
            Panel::Files => self.files_panel.read(cx).editor_mode(),
            Panel::Changes | Panel::PullRequests => self.changes_panel.read(cx).editor_mode(),
        }
    }

    /// Keeps `mode`, picked in the main view, as the shown panel's.
    fn keep_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        match self.panel(cx) {
            Panel::Files => (self.files_panel).update(cx, |panel, _| panel.set_editor_mode(mode)),
            Panel::Changes | Panel::PullRequests => {
                (self.changes_panel).update(cx, |panel, _| panel.set_editor_mode(mode))
            }
        }
    }

    /// Picks how the shown panel shows files, as the mode switcher does.
    #[cfg(feature = "mocks")]
    pub(crate) fn set_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.keep_editor_mode(mode, cx);
        let changes_shown = self.panel(cx) == Panel::Changes;
        (self.main_view).update(cx, |main_view, cx| {
            main_view.follow_panel(changes_shown, mode, cx)
        });
    }

    /// Follows what happened in the Changes panel in the main view.
    fn follow_changes_panel(
        &mut self,
        _: Entity<ChangesPanel>,
        event: &ChangesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChangesEvent::Picked { key, symbol } => (self.main_view).update(cx, |main_view, cx| {
                main_view.select(key.clone(), *symbol, cx)
            }),
            ChangesEvent::LayoutChanged => {
                (self.main_view).update(cx, |main_view, cx| main_view.forget_symbol(cx))
            }
            ChangesEvent::DiscardPicked(paths) => self.discard(paths.clone(), cx),
            ChangesEvent::DiscardAllPicked => self.discard_all(cx),
            ChangesEvent::UncommittedTaken => self.close_gone_files(cx),
            ChangesEvent::StashRestored => (self.main_view).update(cx, |main_view, cx| {
                main_view.select_first_unless_selected(cx)
            }),
            ChangesEvent::CommitUndone(sha) => self.close_undone_commit(sha, cx),
            ChangesEvent::Answered => self.show_panel(Panel::Changes, cx),
        }
    }

    /// Closes the tabs of the files of the commit with `sha`, which came off the branch, and the
    /// commit in the Changes panel if the file shown was one of them.
    fn close_undone_commit(&mut self, sha: &SharedString, cx: &mut Context<Self>) {
        let shown = Source::Commit(sha.clone());
        if (self.main_view.read(cx).selected()).is_some_and(|key| key.source == shown) {
            (self.changes_panel).update(cx, |panel, cx| panel.close_commit(cx));
        }
        (self.main_view).update(cx, |main_view, cx| main_view.close_commit_files(&shown, cx));
    }

    /// Shows the file picked or created in the Files panel. A created file takes the caret.
    fn follow_files_panel(
        &mut self,
        _: &Entity<FilesPanel>,
        event: &FilesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (FilesEvent::Picked(path) | FilesEvent::Created(path)) = event;
        (self.main_view).update(cx, |main_view, cx| {
            main_view.select_uncommitted_path(path, cx)
        });
        if let FilesEvent::Created(_) = event {
            window.focus(&self.main_view.read(cx).editor().focus_handle(cx), cx);
        }
    }

    /// Follows what's picked and shown in the main view in the panels.
    fn follow_main_view(
        &mut self,
        _: Entity<MainView>,
        event: &MainViewEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            MainViewEvent::Picked(key) => {
                if key.source == Source::Uncommitted {
                    (self.files_panel).update(cx, |panel, cx| panel.follow(&key.path, cx));
                }
            }
            MainViewEvent::SelectionChanged { file, symbol } => {
                let (file, symbol) = (file.clone(), *symbol);
                let uncommitted = (file.as_ref())
                    .filter(|key| key.source == Source::Uncommitted)
                    .map(|key| key.path.clone());
                (self.changes_panel).update(cx, |panel, cx| panel.set_selected(file, symbol, cx));
                (self.files_panel).update(cx, |panel, cx| panel.set_selected(uncommitted, cx));
            }
            MainViewEvent::ModePicked(mode) => self.keep_editor_mode(*mode, cx),
        }
    }

    /// Checks out a branch, then shows its changes from the top. Git's refusal toasts, since no
    /// control here started it.
    pub(crate) fn check_out(&mut self, checkout: Checkout, cx: &mut Context<Self>) {
        let again = checkout.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, |this, _, cx| this.check_out(again, cx));
        if !trusted {
            return;
        }
        let (project, worktree) = (self.worktree.project, self.worktree.path.clone());
        let change = self.worktree.projects.update(cx, |projects, cx| {
            projects.check_out(project, &worktree, checkout, cx)
        });
        cx.spawn(async move |this, cx| {
            if change.await.is_ok() {
                this.update(cx, |this, cx| {
                    (this.changes_panel).update(cx, |panel, cx| panel.close_commit(cx));
                    this.close_gone_files(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn close_gone_files(&mut self, cx: &mut Context<Self>) {
        (self.main_view).update(cx, |main_view, cx| main_view.close_gone_files(cx));
    }

    /// Esc takes back the question Abort or Delete asks.
    fn disarm(&mut self, _: &Disarm, _: &mut Window, cx: &mut Context<Self>) {
        if (self.main_view).update(cx, |main_view, cx| main_view.disarm_delete(cx)) {
            return;
        }
        if !(self.changes_panel).update(cx, |panel, cx| panel.disarm_abort(cx)) {
            cx.propagate();
        }
    }

    /// Puts the cursor on `line` of the editor's file, counted from zero, and focuses the editor,
    /// as the palette's `line:` does.
    pub(crate) fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        (self.main_view).update(cx, |main_view, cx| main_view.go_to_line(line, window, cx));
    }
}

impl EventEmitter<GearClicked> for ProjectView {}

impl EventEmitter<TrustWanted> for ProjectView {}

/// Shows `notice` beside `control` for a while.
fn show_notice(
    notices: &Entity<ControlNotice<Control>>,
    control: Control,
    notice: Notice,
    cx: &mut App,
) {
    notices.update(cx, |notices, cx| {
        notices.show(control, notice, |notices| notices, cx);
        cx.notify();
    });
}

impl Focusable for ProjectView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProjectView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("project")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::copy_path))
            .on_action(cx.listener(Self::commit_staged))
            .on_action(cx.listener(Self::filter_files))
            .on_action(cx.listener(Self::on_new_file))
            .on_action(cx.listener(Self::disarm))
            .flex()
            .flex_1()
            .min_h_0()
            .child({
                if self.panel(cx) != Panel::Changes {
                    // None of the Changes panel's controls are drawn to claim.
                    (self.changes_panel).update(cx, |panel, _| panel.release_claims());
                }
                self.rail.clone()
            })
            .child(match &self.pull_requests {
                Some(page) if self.panel(cx) == Panel::PullRequests => page.clone(),
                _ => self.main_view.clone().into(),
            })
            .children(self.closed_terminals(cx))
    }
}

#[cfg(test)]
mod tests;
