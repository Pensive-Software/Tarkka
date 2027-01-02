//! The open project: the rail of panels, the branch timeline in the Changes panel, and the
//! selected file's diff beside them.

pub(crate) mod background_fetch;
pub(crate) mod base_branch;
mod changes_panel;
mod closed_terminals;
mod conflict_screen;
mod discard;
pub(crate) mod files_options;
mod files_panel;
mod main_view;
#[cfg(feature = "mocks")]
mod mocks;
mod open_pull_request;
mod pull_request_page;
mod rail;
mod recent_views;
mod resolving;
mod selected_file;
mod shown_worktree;
pub(crate) mod tab_options;
mod trust_wanted;
pub(crate) mod unsaved_files;
mod view_switcher;
mod wording;
pub(crate) mod worktree_folder;

use std::path::{Path, PathBuf};

use components::IconName;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window, actions, div, prelude::*,
};
use model::{Checkout, FileKey, Finished, Load, Notice, OpenPanel, ProjectId, Projects, Source};
use strum::VariantArray;
use theme::Dp;

pub(crate) use self::main_view::{MainView, tabs::TabItem};
use self::{
    changes_panel::{ChangesEvent, ChangesPanel},
    files_panel::{FilesEvent, FilesPanel, new_file::NewFile},
    main_view::MainViewEvent,
    pull_request_page::PullRequestPage,
    rail::{PanelRail, RailEvent},
    recent_views::RecentViews,
    resolving::Resolving,
    selected_file::SelectedFile,
    shown_worktree::ShownWorktree,
    view_switcher::ViewSwitcher,
};
use crate::{
    blame::{ToggleBlame, toggle_blame},
    control_notice::ControlNotice,
    editor::Editor,
    key_binding,
    popover::Popover,
    rail_gear::GearClicked,
    read_error::RunFix,
};

#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

actions!(
    project,
    [CopyPath, CommitStaged, FilterFiles, SearchCommits, Disarm]
);

pub(crate) use changes_panel::{DiscardVerb, StashVerb, merge_commits, part_of};
pub(crate) use trust_wanted::TrustWanted;

const CONTEXT: &str = "ProjectView";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("secondary-shift-c", CopyPath, Some(CONTEXT), cx),
        key_binding("secondary-enter", CommitStaged, Some(CONTEXT), cx),
        key_binding("secondary-p", FilterFiles, Some(CONTEXT), cx),
        key_binding("secondary-alt-b", ToggleBlame, Some(CONTEXT), cx),
        key_binding("secondary-f", SearchCommits, Some(CONTEXT), cx),
        // A program in a terminal gets its Esc.
        key_binding("escape", Disarm, Some("ProjectView && !Terminal"), cx),
    ]);
    files_panel::new_file::bind_keys(cx);
    main_view::markdown_page::bind_keys(cx);
    conflict_screen::bind_keys(cx);
    view_switcher::bind_keys(cx);
}

/// Listed in the rail's order. A project opens on the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, VariantArray)]
pub enum Panel {
    Files,
    Changes,
    PullRequests,
}

impl From<OpenPanel> for Panel {
    fn from(panel: OpenPanel) -> Self {
        match panel {
            OpenPanel::Files => Panel::Files,
            OpenPanel::Changes => Panel::Changes,
            OpenPanel::PullRequests => Panel::PullRequests,
        }
    }
}

impl From<Panel> for OpenPanel {
    fn from(panel: Panel) -> Self {
        match panel {
            Panel::Files => OpenPanel::Files,
            Panel::Changes => OpenPanel::Changes,
            Panel::PullRequests => OpenPanel::PullRequests,
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Fetch,
    Pull,
    Push,
    /// Stands where Pull does while a merge, a rebase or a revert is left to finish.
    Abort,
    /// Continues a rebase too, while one is left to finish.
    Commit,
    StageAll,
    /// On the row of the commit being reverted.
    Revert,
    Stash,
    /// The Stashed row's Pop, where what's done to any stash reports.
    Stashed(StashVerb),
    NewFile,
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
            Control::StageAll => "Stage all",
            Control::Revert => "Revert",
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
    rail: Entity<PanelRail>,
    /// In place of the main view while Pull requests shows, once it has.
    pull_requests: Option<PullRequestPage>,
    resolving: Option<Resolving>,
    /// Watches the terminal a fix for Git runs in.
    fixing: Option<Subscription>,
    recent: RecentViews,
    switcher: Popover<ViewSwitcher>,
    focus_handle: FocusHandle,
    _subscriptions: [Subscription; 13],
}

impl ProjectView {
    /// Reads the worktree's changes the first time it's shown.
    pub fn new(
        projects: Entity<Projects>,
        project: ProjectId,
        worktree: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let notice = cx.new(|_| ControlNotice::default());
        let shown = ShownWorktree::new(projects.clone(), project, worktree.clone(), cx);
        let selected = cx.new(|_| SelectedFile::default());
        let changes_panel = cx.new(|cx| {
            let (selected, notice) = (selected.clone(), notice.clone());
            ChangesPanel::new(shown.clone(), selected, notice, focus_handle.clone(), cx)
        });
        let files_panel = cx.new(|cx| {
            let (selected, notice) = (selected.clone(), notice.clone());
            FilesPanel::new(shown.clone(), selected, notice, focus_handle.clone(), cx)
        });
        let rail = cx.new(|cx| {
            let (changes, files) = (changes_panel.clone().into(), files_panel.clone().into());
            PanelRail::new(notice, changes, files, cx)
        });
        let main_view = cx.new(|cx| {
            let (rail, focus_handle) = (rail.clone(), focus_handle.clone());
            MainView::new(shown.clone(), selected, rail, focus_handle, window, cx)
        });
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
        let changes_happened = cx.subscribe_in(&changes_panel, window, Self::follow_changes_panel);
        let files_happened = cx.subscribe_in(&files_panel, window, Self::follow_files_panel);
        let main_view_happened = cx.subscribe_in(&main_view, window, Self::follow_main_view);
        let changes_trust = cx.subscribe(&changes_panel, |_, _, wanted: &TrustWanted, cx| {
            cx.emit(wanted.clone())
        });
        let main_view_trust = cx.subscribe(&main_view, |_, _, wanted: &TrustWanted, cx| {
            cx.emit(wanted.clone())
        });
        let rail_picked = cx.subscribe(&rail, |this, _, RailEvent::PanelPicked(panel), cx| {
            this.press_rail(*panel, cx)
        });
        let gear_clicked = cx.subscribe(&rail, |_, _, gear: &GearClicked, cx| {
            cx.emit(GearClicked {
                new_window: gear.new_window,
            })
        });
        let changes_read = cx.observe_in(&worktree_state, window, |this, _, window, cx| {
            this.follow_conflicts(window, cx)
        });
        let committed = cx.subscribe_in(
            &projects,
            window,
            |this, _, finished: &Finished, window, cx| {
                if this.worktree.finished(finished) == Some(Control::Commit) {
                    this.follow_conflicts(window, cx)
                }
            },
        );
        let files = match worktree_state.read(cx).files() {
            Some(_) => Task::ready(Ok(())),
            None => projects.update(cx, |projects, cx| projects.read_files(worktree.clone(), cx)),
        };
        cx.spawn(async move |this, cx| {
            if files.await.is_ok() {
                this.update(cx, |this, cx| {
                    (this.main_view).update(cx, |main_view, cx| main_view.open_readme(cx))
                })
                .ok();
            }
        })
        .detach();
        background_fetch::fetch(&projects, &worktree, cx);
        // Git may have changed while another app had focus, and the remotes while Tarkka was
        // away.
        let refocused = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                this.read_again(cx);
                background_fetch::fetch(&this.worktree.projects, &this.worktree.path, cx);
            }
        });
        let main_view_shows = cx.observe(&main_view, |this, _, cx| this.note_shown(cx));
        let rail_shows = cx.observe(&rail, |this, _, cx| this.note_shown(cx));
        let view_shows = cx.observe_self(Self::note_shown);
        let mut view = Self {
            worktree: shown,
            changes_panel,
            files_panel,
            main_view,
            rail,
            pull_requests: None,
            resolving: None,
            fixing: None,
            recent: RecentViews::default(),
            switcher: Popover::default(),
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
                changes_read,
                committed,
                main_view_shows,
                rail_shows,
                view_shows,
            ],
        };
        view.show_panel(Panel::VARIANTS[0], cx);
        view
    }

    pub(crate) fn worktree(&self) -> &Path {
        &self.worktree.path
    }

    pub(crate) fn main_view(&self) -> &Entity<MainView> {
        &self.main_view
    }

    fn copy_path(&mut self, _: &CopyPath, _window: &mut Window, cx: &mut Context<Self>) {
        if !(self.changes_panel).update(cx, |panel, cx| panel.copy_path(cx)) {
            cx.propagate();
        }
    }

    pub(crate) fn sync(&mut self, control: Control, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.sync(control, cx));
    }

    pub(crate) fn merge(&mut self, branch: SharedString, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.merge(branch, cx));
    }

    pub(crate) fn abort(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.abort(cx));
    }

    /// Shows the Changes panel, whose More button reports how it went.
    pub(crate) fn stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.stash(window, cx));
    }

    pub(crate) fn use_stash(&mut self, verb: StashVerb, sha: SharedString, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.use_stash(verb, sha, cx));
    }

    pub(crate) fn start_amend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.changes_panel).update(cx, |panel, cx| panel.start_amend(window, cx)) {
            self.show_panel(Panel::Changes, cx);
        }
    }

    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.undo_last_commit(window, cx));
    }

    /// The terminal is in the main view, so this leaves a page of pull requests or conflicts.
    fn run_fix(&mut self, RunFix(command): &RunFix, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel(cx) == Panel::PullRequests {
            self.show_panel(Panel::Files, cx);
        }
        self.leave_conflicts(cx);
        let terminal = (self.main_view).update(cx, |main_view, cx| {
            main_view.run_command(command.clone(), window, cx)
        });
        self.fixing = terminal.map(|terminal| {
            cx.observe(&terminal, |this, terminal, cx| {
                if !terminal.read(cx).is_running() {
                    this.fixing = None;
                    this.read_again(cx);
                }
            })
        });
    }

    /// Reads what Git may have changed outside Tarkka, and what couldn't be read before.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        let (project, worktree) = (self.worktree.project, self.worktree.path.clone());
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.refresh(project, worktree, cx));
        self.catch_up_pull_requests(cx);
    }

    fn commit_staged(&mut self, _: &CommitStaged, window: &mut Window, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.commit_staged(window, cx));
    }

    pub(crate) fn focus_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.focus_message(window, cx));
    }

    pub(crate) fn panel(&self, cx: &App) -> Panel {
        self.rail.read(cx).panel()
    }

    /// Kept so a worktree opened in this one's place opens at the same width.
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

    fn search_commits(&mut self, _: &SearchCommits, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel(cx) != Panel::Changes {
            return cx.propagate();
        }
        (self.changes_panel).update(cx, |panel, cx| panel.open_search(window, cx));
    }

    /// Goes at the root when no file is open.
    pub(crate) fn new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.main_view.read(cx).shown_uncommitted(cx);
        let folder = shown
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.new_file_in(folder, window, cx);
    }

    fn new_file_in(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Files, cx);
        (self.files_panel).update(cx, |panel, cx| panel.new_file_in(folder, window, cx));
    }

    fn on_new_file(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        self.new_file(window, cx);
    }

    /// Shows the panel that did when the worktree last showed.
    pub(crate) fn show_remembered_panel(&mut self, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.read(cx);
        if let Some(tabs) = projects.remembered_tabs(&self.worktree.path) {
            self.show_panel(tabs.panel.into(), cx);
        }
    }

    /// Pull requests answer with a notice instead where there's no forge to read them from.
    pub fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.leave_conflicts(cx);
        match panel {
            Panel::Changes | Panel::Files => {
                self.rail.update(cx, |rail, cx| rail.show(panel, cx));
                (self.main_view).update(cx, |main_view, cx| main_view.follow_panel(cx));
            }
            Panel::PullRequests => self.show_pull_requests(cx),
        }
    }

    /// Changes also brings the uncommitted changes back after the user closed every tab. Pull
    /// requests goes back to the list from the one that's open.
    fn press_rail(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel == Panel::Changes {
            (self.main_view).update(cx, |main_view, _| main_view.stop_being_emptied());
        }
        if panel == Panel::PullRequests && panel == self.panel(cx) {
            self.close_pull_request(cx);
        }
        self.show_panel(panel, cx);
    }

    fn follow_changes_panel(
        &mut self,
        _: &Entity<ChangesPanel>,
        event: &ChangesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChangesEvent::ResolvePicked(path) => self.resolve_conflicts(path.clone(), window, cx),
            ChangesEvent::Picked(key)
                if key.source == Source::Uncommitted
                    && self.worktree.changes(cx).stopped_on(&key.path) =>
            {
                self.resolve_conflicts(Some(key.path.clone()), window, cx)
            }
            ChangesEvent::Picked(key) => {
                (self.main_view).update(cx, |main_view, cx| main_view.show_change(key.clone(), cx))
            }
            ChangesEvent::CommitOpened(sha) => (self.main_view).update(cx, |main_view, cx| {
                main_view.open_page(&Source::Commit(sha.clone()), cx);
            }),
            ChangesEvent::DiscardPicked(paths) => self.discard(paths.clone(), cx),
            ChangesEvent::DeletePicked(path) => self.delete(path, cx),
            ChangesEvent::DiscardAllPicked => self.discard_all(cx),
            ChangesEvent::UncommittedTaken => self.close_gone_files(cx),
            ChangesEvent::StashRestored => {
                (self.main_view).update(cx, |main_view, cx| main_view.show_changes_unless_file(cx))
            }
            ChangesEvent::CommitUndone(sha) => self.close_undone_commit(sha, cx),
            ChangesEvent::Reverted => {
                (self.changes_panel).update(cx, |panel, cx| panel.close_search(window, cx));
                (self.main_view).update(cx, |main_view, cx| {
                    main_view.open_page(&Source::Uncommitted, cx);
                });
            }
            ChangesEvent::Answered => self.show_panel(Panel::Changes, cx),
        }
    }

    fn close_undone_commit(&mut self, sha: &SharedString, cx: &mut Context<Self>) {
        let shown = Source::Commit(sha.clone());
        if (self.main_view.read(cx).shown_file(cx)).is_some_and(|key| key.source == shown) {
            (self.changes_panel).update(cx, |panel, cx| panel.close_commit(cx));
        }
        (self.main_view).update(cx, |main_view, cx| main_view.close_commit_files(&shown, cx));
        self.recent.forget_source(&shown);
    }

    /// A created file takes the caret.
    fn follow_files_panel(
        &mut self,
        _: &Entity<FilesPanel>,
        event: &FilesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = match event {
            FilesEvent::Picked(path) | FilesEvent::Created(path) => path,
            FilesEvent::DeletePicked(path) => return self.delete(path, cx),
        };
        (self.main_view).update(cx, |main_view, cx| {
            main_view.select_uncommitted_path(path, cx)
        });
        if let FilesEvent::Created(_) = event {
            (self.main_view).update(cx, |main_view, cx| main_view.show_text(cx));
            window.focus(&self.main_view.read(cx).editor().focus_handle(cx), cx);
        }
    }

    fn follow_main_view(
        &mut self,
        _: &Entity<MainView>,
        event: &MainViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MainViewEvent::Picked(key) => {
                self.leave_conflicts(cx);
                if key.source == Source::Uncommitted {
                    (self.files_panel).update(cx, |panel, cx| panel.follow(&key.path, cx));
                }
            }
            MainViewEvent::ResolvePicked(path) => {
                self.resolve_conflicts(Some(path.clone()), window, cx)
            }
            MainViewEvent::OpenDefinition(key, offset) => {
                let (key, offset) = (key.clone(), *offset);
                (self.main_view).update(cx, |main_view, cx| {
                    main_view.show_definition(key, offset, window, cx)
                });
            }
            MainViewEvent::OpenPullRequest(pull) => {
                self.go_to_pull_request((**pull).clone(), window, cx)
            }
            MainViewEvent::ClosedByHand(views) => self.recent.forget(views),
            MainViewEvent::ToggleStaged(path) => {
                (self.changes_panel).update(cx, |panel, cx| panel.toggle_staged(path, cx))
            }
        }
    }

    /// Git's refusal toasts, since no control here started it.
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

    fn disarm(&mut self, _: &Disarm, window: &mut Window, cx: &mut Context<Self>) {
        let shows = self.panel(cx) == Panel::Changes;
        let stopped = (self.changes_panel).update(cx, |panel, cx| {
            panel.disarm_abort(cx) || shows && panel.close_search(window, cx)
        });
        if !stopped {
            cx.propagate();
        }
    }

    /// `line` counts from zero.
    pub(crate) fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.conflict_screen().cloned() {
            Some(screen) => screen.update(cx, |screen, cx| screen.go_to_line(line, window, cx)),
            None => {
                (self.main_view).update(cx, |main_view, cx| main_view.go_to_line(line, window, cx))
            }
        }
    }

    /// Looks on the conflict screen or in the main view, whichever shows.
    pub(crate) fn shown_editor<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<Editor>> {
        match self.conflict_screen() {
            Some(screen) => screen.read(cx).editor(),
            None => Some(self.main_view.read(cx).editor()),
        }
    }

    /// Looks on the conflict screen or in the main view, whichever shows.
    pub(crate) fn shown_uncommitted(&self, cx: &App) -> Option<PathBuf> {
        match self.conflict_screen() {
            Some(screen) => screen.read(cx).shown_path().map(Path::to_path_buf),
            None => self.main_view.read(cx).shown_uncommitted(cx),
        }
    }
}

impl EventEmitter<GearClicked> for ProjectView {}

impl EventEmitter<TrustWanted> for ProjectView {}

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
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.conflict_screen() {
            Some(screen) => screen.focus_handle(cx),
            None => self.focus_handle.clone(),
        }
    }
}

impl Render for ProjectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(screen) = self.conflict_screen().cloned() {
            return div()
                .flex()
                .flex_1()
                .min_h_0()
                .on_action(cx.listener(Self::run_fix))
                .on_action(cx.listener(Self::next_view))
                .on_action(cx.listener(Self::previous_view))
                .child(screen)
                .children(self.view_switcher(window, cx))
                .into_any_element();
        }
        self.focus_pull_request(window, cx);
        div()
            .id("project")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::copy_path))
            .on_action(cx.listener(Self::commit_staged))
            .on_action(cx.listener(Self::filter_files))
            .on_action(
                cx.listener(|this, _: &ToggleBlame, _, cx| toggle_blame(this.worktree.scope(), cx)),
            )
            .on_action(cx.listener(Self::search_commits))
            .on_action(cx.listener(Self::on_new_file))
            .on_action(cx.listener(Self::disarm))
            .on_action(cx.listener(Self::run_fix))
            .on_action(cx.listener(Self::next_view))
            .on_action(cx.listener(Self::previous_view))
            .flex()
            .flex_1()
            .min_h_0()
            .child(self.rail.clone())
            .child(match (self.shown_pull_request(cx), &self.pull_requests) {
                (Some(open), _) => open.clone().into_any_element(),
                (None, Some(shown)) if self.panel(cx) == Panel::PullRequests => {
                    shown.page.clone().into_any_element()
                }
                _ => self.main_view.clone().into_any_element(),
            })
            .children(self.closed_terminals(cx))
            .children(self.view_switcher(window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
