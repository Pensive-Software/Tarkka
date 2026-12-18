//! The open project: the rail of panels, the branch timeline in the Changes panel, and the
//! selected file's diff beside them.

pub(crate) mod background_fetch;
pub(crate) mod base_branch;
mod changes_panel;
mod close_unsaved;
mod closed_terminals;
mod conflicts;
mod deleted_side;
mod discard;
mod file_tree;
pub(crate) mod files_options;
mod files_panel;
mod half;
mod main_view;
#[cfg(feature = "mocks")]
mod mocks;
mod new_file;
mod run_logs;
mod side_panel;
mod split;
mod tab_drag;
mod tab_menu;
pub(crate) mod tab_options;
mod tabs;
mod terminals;
mod tree;
mod tree_menu;
pub(crate) mod worktree_folder;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use components::{ConfirmState, IconName, Rail, RailItem};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window, actions, div, prelude::*,
};
use model::{
    Changes, Checkout, Document, FileChange, FileKey, GitWork, Load, Notice, Opened, ProjectId,
    Projects, Source, WorktreeFiles, WorktreeState,
};
#[cfg(feature = "mocks")]
use model::{Operation, Origin};
use settings::Scope;
use strum::VariantArray;
use theme::Dp;

pub(crate) use self::tabs::TabItem;
use self::{
    changes_panel::{ChangesEvent, ChangesPanel},
    close_unsaved::UnsavedClose,
    files_panel::FilesPanel,
    half::Half,
    split::Split,
    tab_drag::TabDrag,
    tab_menu::TabMenu,
    tab_options::{TABS, TabsMode},
    tabs::{FileTab, Tab, TabId},
};
use crate::{
    PANEL,
    control_notice::ControlNotice,
    editor::{ConflictsPassed, Editor, Mode, OpenDefinition, Place},
    key_binding,
    popover::Popover,
    rail_gear::{GearClicked, rail_gear},
    view_callback_with,
};

#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

actions!(project, [CopyPath, CommitStaged, FilterFiles, Disarm]);

#[cfg(feature = "mocks")]
pub(crate) use changes_panel::Rewrite;
pub(crate) use changes_panel::{DiscardVerb, StashVerb, merge_commits};

const CONTEXT: &str = "ProjectView";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("secondary-shift-c", CopyPath, Some(CONTEXT), cx),
        key_binding("secondary-enter", CommitStaged, Some(CONTEXT), cx),
        key_binding("secondary-p", FilterFiles, Some(CONTEXT), cx),
        key_binding("escape", Disarm, Some(CONTEXT), cx),
    ]);
    new_file::bind_keys(cx);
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

    /// Whether it's in the Changes header, whose tooltip shows under the header's right edge.
    fn in_header(self) -> bool {
        matches!(
            self,
            Control::Fetch | Control::Pull | Control::Push | Control::Abort
        )
    }

    /// The Git work it's named for, for a control that runs Git: the first it starts.
    fn work(self) -> Option<GitWork> {
        GitWork::ALL
            .into_iter()
            .find(|&work| Control::starting(work) == self)
    }

    /// The Git work whose results it shows. The Stashed row's button shows any stash's.
    fn shows(self) -> Vec<GitWork> {
        let shows = |work| match (Control::starting(work), self) {
            (Control::Stashed(_), Control::Stashed(_)) => true,
            (starting, control) => starting == control,
        };
        GitWork::ALL
            .into_iter()
            .filter(|&work| shows(work))
            .collect()
    }

    /// The control that starts `work`.
    fn starting(work: GitWork) -> Self {
        match work {
            GitWork::Fetch => Control::Fetch,
            GitWork::Pull => Control::Pull,
            GitWork::Push => Control::Push,
            GitWork::Commit => Control::Commit,
            GitWork::Stash => Control::Stash,
            GitWork::PopStash => Control::Stashed(StashVerb::Pop),
            GitWork::ApplyStash => Control::Stashed(StashVerb::Apply),
            GitWork::DropStash => Control::Stashed(StashVerb::Drop),
            GitWork::ContinueRebase => Control::Commit,
            GitWork::AbortMerge | GitWork::AbortRebase => Control::Abort,
        }
    }
}

pub struct ProjectView {
    projects: Entity<Projects>,
    project: ProjectId,
    /// The worktree shown, the project's main one or a linked one.
    worktree: PathBuf,
    /// What's read and opened in the worktree, which redraws the view when it changes.
    worktree_state: Entity<WorktreeState>,
    changes_panel: Entity<ChangesPanel>,
    files_panel: FilesPanel,
    /// The main view, or once it's split, the half used last, while `split` keeps the other.
    half: Half,
    split: Option<Split>,
    /// Whether the halves joined since the focus was last lost, which takes it to what's left.
    joined: bool,
    tab_drag: TabDrag,
    tab_menu: Popover<TabMenu>,
    unsaved_close: Popover<UnsavedClose>,
    /// Whether the user closed every tab, which leaves the main view empty until they select a
    /// file, rather than showing the first change.
    emptied: bool,
    /// The notices on the view's controls and the Changes panel's, one tooltip at a time between
    /// them.
    notice: Entity<ControlNotice<Control>>,
    /// The file being created, while the backend makes it.
    creating_file: Option<Task<()>>,
    panel: Panel,
    /// How wide its edge was dragged, before it's kept within the window.
    panel_width: Dp,
    rail_hovered: Option<usize>,
    gear_hovered: bool,
    /// How the editor shows files while the Changes panel is shown: their changes, until another
    /// mode is picked there.
    changes_editor_mode: Mode,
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
        let focus_handle = cx.focus_handle();
        let notice = cx.new(|_| ControlNotice::default());
        let changes_panel = cx.new(|cx| {
            let notice = notice.clone();
            let (projects, worktree) = (projects.clone(), worktree.clone());
            ChangesPanel::new(
                projects,
                project,
                worktree,
                notice,
                focus_handle.clone(),
                cx,
            )
        });
        let worktree_state = projects.update(cx, |projects, cx| projects.worktree(&worktree, cx));
        let read = worktree_state.read(cx).changes_load();
        if !matches!(read, Some(Load::Loading | Load::Ready(_))) {
            // A failure shows in place of the timeline, and Projects reports it.
            projects
                .update(cx, |projects, cx| {
                    projects.read_changes(worktree.clone(), cx)
                })
                .detach();
        }
        let followed = cx.observe(&worktree_state, |this, _, cx| this.follow_projects(cx));
        let subscription = cx.observe(&projects, |this, _, cx| this.follow_projects(cx));
        let noticed = cx.observe(&notice, |_, _, cx| cx.notify());
        let changes_happened = cx.subscribe(&changes_panel, Self::follow_changes_panel);
        let trust_wanted = cx.subscribe(&changes_panel, |_, _, _: &TrustWanted, cx| {
            cx.emit(TrustWanted)
        });
        if worktree_state.read(cx).files().is_none() {
            projects
                .update(cx, |projects, cx| projects.read_files(worktree.clone(), cx))
                .detach();
        }
        let half = Half::new(Scope::Project(project.0), window, cx);
        background_fetch::fetch(&projects, &worktree, cx);
        // Git may have changed while another app had focus, and the remotes while Tarkka was
        // away.
        let refocused = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                let worktree = this.worktree.clone();
                this.projects.update(cx, |projects, cx| {
                    projects.refresh(this.project, worktree.clone(), cx)
                });
                background_fetch::fetch(&this.projects, &worktree, cx);
            }
        });
        let mut view = Self {
            projects,
            project,
            worktree,
            worktree_state,
            changes_panel,
            files_panel: FilesPanel::new(cx),
            half,
            split: None,
            joined: false,
            tab_drag: TabDrag::default(),
            tab_menu: Popover::default(),
            unsaved_close: Popover::default(),
            emptied: false,
            notice,
            creating_file: None,
            panel: Panel::VARIANTS[0],
            panel_width: PANEL,
            rail_hovered: None,
            gear_hovered: false,
            changes_editor_mode: Mode::Changes,
            focus_handle,
            _subscriptions: [
                followed,
                subscription,
                refocused,
                noticed,
                changes_happened,
                trust_wanted,
                Self::join_when_tabs_off(cx),
                Self::refocus_after_join(window, cx),
            ],
        };
        view.show_panel(view.panel, cx);
        view
    }

    /// Redraws the view as `editor` changes, for whether its file has unsaved edits, and answers
    /// what it asks of the half it's in.
    fn follow_editor(editor: &Entity<Editor>, cx: &mut Context<Self>) -> [Subscription; 3] {
        let editing = cx.observe(editor, |_, _, cx| cx.notify());
        let definition = cx.subscribe(editor, |this, editor, OpenDefinition(key), cx| {
            this.use_half_of(&editor);
            this.select(key.clone(), None, cx)
        });
        let conflicts = cx.subscribe(editor, |this, editor, ConflictsPassed(step), cx| {
            this.use_half_of(&editor);
            this.leave_conflicts(*step, cx)
        });
        [editing, definition, conflicts]
    }

    /// The editor of the half used last.
    pub(crate) fn editor(&self) -> &Entity<Editor> {
        &self.half.editor
    }

    fn scope(&self) -> Scope {
        Scope::Project(self.project.0)
    }

    pub(crate) fn worktree(&self) -> &Path {
        &self.worktree
    }

    /// Follows what's read of the worktree and its project. Changes read after the view opened
    /// select their first file while the Changes panel shows, as if they'd been there from the
    /// start.
    fn follow_projects(&mut self, cx: &mut Context<Self>) {
        let changes = self.changes(cx);
        self.in_each_half(|this| {
            for tab in this.half.tabs.files_mut() {
                tab.changed |= changes.find(&tab.key).is_some();
            }
            this.show_selected(cx);
        });
        self.show_first_if_none(cx);
        cx.notify()
    }

    fn select_first(&mut self, cx: &mut Context<Self>) {
        let first = self.changes(cx).uncommitted.first().map(|file| FileKey {
            source: Source::Uncommitted,
            path: file.path.clone(),
        });
        if let Some(key) = first {
            self.select(key, None, cx);
        }
    }

    /// The branch checked out in the worktree, or none when its head is detached.
    fn branch(&self, cx: &App) -> Option<SharedString> {
        let projects = self.projects.read(cx);
        projects.branch(self.project, &self.worktree).cloned()
    }

    /// The worktree's changes as cached, or none until they've been read. Shared with the cache,
    /// so this copies no files.
    fn changes(&self, cx: &App) -> Arc<Changes> {
        let state = self.worktree_state.read(cx);
        state.changes().cloned().unwrap_or_default()
    }

    /// The worktree's files as cached, or none until they've been read.
    fn files(&self, cx: &App) -> Option<Arc<WorktreeFiles>> {
        self.worktree_state.read(cx).files().cloned()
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
        let operation = Operation::git(&self.worktree, work);
        self.projects
            .update(cx, |projects, _| projects.show_running(operation));
        cx.notify();
    }

    /// Selects the `index`th uncommitted file, as clicking it does.
    #[cfg(feature = "mocks")]
    pub fn select_uncommitted(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.changes(cx).uncommitted.get(index) {
            let key = FileKey {
                source: Source::Uncommitted,
                path: file.path.clone(),
            };
            self.select(key, None, cx);
        }
    }

    /// Picks how the shown panel shows files, as the mode switcher does. The other panel keeps
    /// its own mode.
    fn set_editor_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        *self.panel_editor_mode() = mode;
        self.show_panel_editor_mode(cx);
    }

    fn panel_editor_mode(&mut self) -> &mut Mode {
        match self.panel {
            Panel::Files => &mut self.files_panel.editor_mode,
            // Pull requests is never the shown panel yet.
            Panel::Changes | Panel::PullRequests => &mut self.changes_editor_mode,
        }
    }

    /// Shows files in both halves the way the shown panel picked.
    fn show_panel_editor_mode(&mut self, cx: &mut Context<Self>) {
        let mode = *self.panel_editor_mode();
        self.in_each_half(|this| {
            this.half.editor.update(cx, |editor, cx| {
                if editor.mode() != mode {
                    editor.set_mode(mode, cx)
                }
            })
        });
    }

    /// Focuses the editor and types `text` at the start of the selected file once it's open.
    #[cfg(feature = "mocks")]
    pub fn type_when_open(
        &mut self,
        text: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.half.editor.focus_handle(cx), cx);
        let mut typed = false;
        cx.observe(&self.half.editor, move |_, editor, cx| {
            if !typed && editor.read(cx).document().is_some() {
                typed = true;
                editor.update(cx, |editor, cx| editor.type_at(0, text, cx));
            }
        })
        .detach();
    }

    /// Picks the `index`th symbol of the selected file, as clicking it in the symbol layout does.
    #[cfg(feature = "mocks")]
    pub fn select_symbol(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.selected().cloned() {
            self.select(key, Some(index), cx);
        }
    }

    /// The selected file, unless what's selected is a tab of another kind or nothing.
    fn selected(&self) -> Option<&FileKey> {
        self.half.tabs.selected_file().map(|tab| &tab.key)
    }

    /// Shows the file `key` names, in its tab if it has one, or in a new tab at the end of the
    /// half used last.
    fn select(&mut self, key: FileKey, symbol: Option<usize>, cx: &mut Context<Self>) {
        self.emptied = false;
        self.use_half_with(&TabId::File(key.clone()));
        match self.half.tabs.position(&TabId::File(key.clone())) {
            Some(index) => {
                self.half.tabs.select(index);
                if matches!(self.selected_opened(), Some(Load::Failed(_))) {
                    self.open(key.clone(), cx);
                }
            }
            None => {
                let mode = TABS.get_in(self.scope(), cx);
                let changed = self.changes(cx).find(&key).is_some();
                let preview = mode == TabsMode::Preview;
                let tab = Tab::File(FileTab::new(key.clone(), changed, preview));
                match self.half.tabs.preview().filter(|_| preview) {
                    Some(index) => self.half.tabs.replace(index, tab),
                    None => {
                        self.half.tabs.push(tab);
                    }
                }
                self.open(key.clone(), cx);
                if mode == TabsMode::Off {
                    // One file at a time, so the one shown before lets go of its document.
                    let other = |tab: &Tab, cx: &App| matches!(tab, Tab::File(file) if file.key != key && !file.unsaved(cx));
                    self.close_tabs(other, cx);
                }
            }
        }
        if key.source == Source::Uncommitted {
            self.files_panel.follow(&key.path, self.scope(), cx);
        }
        self.half
            .entering_conflicts
            .take_if(|(entering, _)| *entering != key);
        self.half.selected_symbol = symbol;
        self.half.resolving = None;
        self.half.delete_file = ConfirmState::Idle;
        self.show_selected(cx);
        cx.notify();
    }

    /// Opens the file in `key`'s tab, or again after it failed to open. A failure shows in the
    /// main view, and Projects reports it.
    fn open(&mut self, key: FileKey, cx: &mut Context<Self>) {
        // A file that's open already shows at once.
        if let Some(document) = self.worktree_state.read(cx).document(&key) {
            return self.opened(key, Load::Ready(Opened::Document(document)), cx);
        }
        let worktree = self.worktree.clone();
        let opening = self.projects.update(cx, |projects, cx| {
            projects.open_document(worktree, key.clone(), cx)
        });
        let of = key.clone();
        let opening = cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |this, cx| this.opened(of, opened, cx)).ok();
        });
        if let Some(tab) = self.half.tabs.file_mut(&key) {
            tab.opened = Load::Loading;
            tab.opening = Some(opening);
        }
    }

    /// Keeps how the file in `key`'s tab opened, unless the tab closed meanwhile, which lets the
    /// document go.
    fn opened(&mut self, key: FileKey, opened: Load<Opened>, cx: &mut Context<Self>) {
        let id = TabId::File(key.clone());
        self.in_half_with(&id, |this| this.opened_in_half(key, opened, cx));
    }

    fn opened_in_half(&mut self, key: FileKey, opened: Load<Opened>, cx: &mut Context<Self>) {
        let of = key.clone();
        let observed = opened.document().map(|document| {
            cx.observe(document, move |this, document, cx| {
                // Typing in a preview keeps it.
                if document.read(cx).is_dirty() {
                    this.in_half_with(&TabId::File(of.clone()), |this| {
                        if let Some(tab) = this.half.tabs.file_mut(&of) {
                            tab.preview = false;
                        }
                    });
                }
                cx.notify()
            })
        });
        let Some(tab) = self.half.tabs.file_mut(&key) else {
            return;
        };
        tab.opened = opened;
        tab.opening = None;
        tab.observed = observed;
        if self.selected() == Some(&key) {
            self.show_selected(cx);
        }
        cx.notify();
    }

    /// How opening the selected file went.
    fn selected_opened(&self) -> Option<&Load<Opened>> {
        self.half.tabs.selected_file().map(|tab| &tab.opened)
    }

    /// Shows the tab at `index`, as clicking it does.
    fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.half.tabs.get(index) {
            Some(Tab::File(tab)) => self.select(tab.key.clone(), None, cx),
            Some(Tab::Item(_)) => {
                self.half.tabs.select(index);
                self.show_selected(cx);
                cx.notify();
            }
            None => {}
        }
    }

    /// Keeps the tab at `index` from being taken by the next file opened, as double-clicking a
    /// preview's tab does.
    fn keep_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(Tab::File(tab)) = self.half.tabs.get_mut(index) {
            tab.preview = false;
            cx.notify();
        }
    }

    /// Closes the tab at `index`, as its x does. Closing the selected tab shows the one selected
    /// before it.
    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.half.tabs.get(index).map(Tab::id) {
            self.close_tabs_by_hand(|tab, _| tab.id() == id, window, cx);
        }
    }

    /// Closes every tab that `close` picks in either half. A half with none left gives the other
    /// the whole main view.
    fn close_tabs(&mut self, close: impl Fn(&Tab, &App) -> bool, cx: &mut Context<Self>) {
        self.in_each_half(|this| this.close_tabs_in_half(&close, cx));
        self.join_emptied_half();
    }

    /// Closes every tab of this half that `close` picks, then shows the tab selected before the
    /// one that showed if that one closed, or else nothing.
    fn close_tabs_in_half(&mut self, close: impl Fn(&Tab, &App) -> bool, cx: &mut Context<Self>) {
        let shown = self.half.tabs.selected().map(Tab::id);
        let closing: Vec<usize> = (self.half.tabs.iter().enumerate())
            .filter(|(_, tab)| close(tab, cx))
            .map(|(index, _)| index)
            .collect();
        for &index in closing.iter().rev() {
            if let Tab::Item(item) = self.half.tabs.close(index) {
                item.closed(cx);
            }
        }
        if self.half.tabs.selected().map(Tab::id) == shown {
            return cx.notify();
        }
        match self.half.tabs.selected() {
            Some(Tab::File(tab)) => self.select(tab.key.clone(), None, cx),
            Some(Tab::Item(_)) | None => self.show_selected(cx),
        }
        cx.notify();
    }

    /// Shows the first change once no tab is left, as after a commit took every open file,
    /// unless the user closed them all or the panel isn't Changes.
    fn show_first_if_none(&mut self, cx: &mut Context<Self>) {
        if self.panel == Panel::Changes && self.half.tabs.selected().is_none() && !self.emptied {
            self.select_first(cx);
        }
    }

    /// Opens `item` in a tab of its own at the end of the row and shows it, or shows its tab if
    /// it has one.
    pub(crate) fn open_tab<T: TabItem>(&mut self, item: Entity<T>, cx: &mut Context<Self>) {
        self.emptied = false;
        self.use_half_with(&TabId::Item(item.entity_id()));
        match self.half.tabs.position(&TabId::Item(item.entity_id())) {
            Some(index) => self.half.tabs.select(index),
            None => {
                let observed = cx.observe(&item, |_, _, cx| cx.notify());
                self.half.tabs.push(Tab::item(item, observed));
            }
        }
        self.show_selected(cx);
        cx.notify();
    }

    /// Puts the selected file's document in the editor, once it's open, and says whether its
    /// conflicts are there to settle.
    fn show_selected(&mut self, cx: &mut Context<Self>) {
        let document = self.selected_opened().and_then(Load::document).cloned();
        let selected = self.selected().and_then(|key| self.file(key, cx));
        let conflicted = selected.is_some_and(|file| file.is_conflicted());
        let arrived = document.is_some()
            && self.half.entering_conflicts.as_ref().map(|(key, _)| key) == self.selected();
        let entering = arrived
            .then(|| self.half.entering_conflicts.take())
            .flatten();
        let shown = document.is_some();
        let branch = self.branch(cx);
        let in_progress = self.changes(cx).in_progress.clone();
        let places = in_progress.map(|in_progress| in_progress.sides(branch.as_ref()));
        let place = self.trade_places(document.as_ref(), cx);
        self.half.editor.update(cx, |editor, cx| {
            editor.set_side_places(places, cx);
            editor.set_document_at(document, place, cx);
            editor.set_conflicted(conflicted, cx);
            if let Some((_, step)) = entering {
                editor.enter_conflicts(step, cx);
            }
        });
        self.read_conflict_sides(conflicted && shown, cx);
    }

    /// Keeps where the editor is in the file it shows in that file's tab, for showing `document`
    /// in its place, and takes where the editor was in `document` from its tab.
    fn trade_places(&mut self, document: Option<&Entity<Document>>, cx: &App) -> Option<Place> {
        if self.half.editor.read(cx).document() == document {
            return None;
        }
        self.keep_place(cx);
        let key = document?.read(cx).key();
        self.half
            .tabs
            .file_mut(key)?
            .place
            .take()
            .map(|place| *place)
    }

    /// Keeps where the editor is in the file it shows in that file's tab.
    fn keep_place(&mut self, cx: &App) {
        let editor = self.half.editor.read(cx);
        if let Some(shown) = editor.document()
            && let Some(tab) = self.half.tabs.file_mut(shown.read(cx).key())
        {
            tab.place = Some(Box::new(editor.place()));
        }
    }

    /// Whether the repository is trusted, so it may be changed. Otherwise the window asks for
    /// trust, even before the list of trusted repositories is read.
    fn trusted_or_ask(&self, cx: &mut Context<Self>) -> bool {
        let trusted = self.projects.read(cx).trusts(self.project) == Some(true);
        if !trusted {
            cx.emit(TrustWanted);
        }
        trusted
    }

    /// The change to the file `key` names.
    fn file(&self, key: &FileKey, cx: &App) -> Option<FileChange> {
        file_change(self.worktree_state.read(cx), key)
    }

    /// Copies the path of the file row the pointer rests on in the Changes panel.
    fn copy_path(&mut self, _: &CopyPath, _window: &mut Window, cx: &mut Context<Self>) {
        if !(self.changes_panel).update(cx, |panel, cx| panel.copy_path(cx)) {
            cx.propagate();
        }
    }

    /// Shows `notice` beside `control` for a while.
    fn show_notice(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        show_notice(&self.notice, control, notice, cx);
    }

    /// Lets go of the claims the last frame made, for a window that no longer draws this view.
    pub(crate) fn release_claims(&mut self, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, _| panel.release_claims());
    }

    fn clear_notice(&mut self, control: Control, cx: &mut Context<Self>) {
        self.notice.update(cx, |notices, _| notices.clear(control));
    }

    fn notice_on<'a>(&self, control: Control, cx: &'a App) -> Option<&'a Notice> {
        self.notice.read(cx).on(control)
    }

    /// Answers a control with nothing behind it yet.
    fn use_control(&mut self, control: Control, cx: &mut Context<Self>) {
        self.show_notice(control, Notice::not_wired(control.name()), cx);
    }

    /// Closes the tabs of uncommitted files whose changes are gone, such as by a commit, unless
    /// they have unsaved edits. A file that never had changes, opened from the Files panel,
    /// stays.
    fn close_gone_files(&mut self, cx: &mut Context<Self>) {
        let changes = self.changes(cx);
        self.close_tabs(
            |tab, cx| match tab {
                Tab::File(tab) => {
                    tab.key.source == Source::Uncommitted
                        && tab.changed
                        && changes.find(&tab.key).is_none()
                        && !tab.unsaved(cx)
                }
                Tab::Item(_) => false,
            },
            cx,
        );
        self.show_first_if_none(cx);
    }

    /// Checks out a branch, then shows its changes from the top. Git's refusal toasts, since no
    /// control here started it.
    pub(crate) fn check_out(&mut self, checkout: Checkout, cx: &mut Context<Self>) {
        if !self.trusted_or_ask(cx) {
            return;
        }
        let (project, worktree) = (self.project, self.worktree.clone());
        let change = self.projects.update(cx, |projects, cx| {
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

    /// Follows what happened in the Changes panel in the tabs and the main view.
    fn follow_changes_panel(
        &mut self,
        _: Entity<ChangesPanel>,
        event: &ChangesEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChangesEvent::Picked { key, symbol } => self.select(key.clone(), *symbol, cx),
            ChangesEvent::LayoutChanged => {
                self.half.selected_symbol = None;
                cx.notify();
            }
            ChangesEvent::DiscardPicked(paths) => self.discard(paths.clone(), cx),
            ChangesEvent::UncommittedTaken => self.close_gone_files(cx),
            ChangesEvent::StashRestored => {
                if self.selected().is_none() {
                    self.select_first(cx);
                    self.show_selected(cx);
                }
            }
            ChangesEvent::CommitUndone(sha) => self.close_undone_commit(sha, cx),
        }
    }

    /// Closes the tabs of the files of the commit with `sha`, which came off the branch, and the
    /// commit in the Changes panel if the file shown was one of them.
    fn close_undone_commit(&mut self, sha: &SharedString, cx: &mut Context<Self>) {
        let shown = Source::Commit(sha.clone());
        if self.selected().is_some_and(|key| key.source == shown) {
            (self.changes_panel).update(cx, |panel, cx| panel.close_commit(cx));
        }
        let undone = |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if tab.key.source == shown);
        self.close_tabs(undone, cx);
        self.show_first_if_none(cx);
        cx.notify();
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

    /// Stages or unstages every uncommitted file, as the Changes panel's ring does.
    #[cfg(test)]
    pub fn set_all_staged(&mut self, staged: bool, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.set_all_staged(staged, cx));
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

    /// Takes the newest commit off the branch, as the palette does. The Changes panel shows its
    /// files once it starts.
    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.changes_panel).update(cx, |panel, cx| panel.undo_last_commit(window, cx)) {
            self.show_panel(Panel::Changes, cx);
        }
    }

    /// Commits from the Changes panel, as Ctrl Enter does anywhere in the view.
    fn commit_staged(&mut self, _: &CommitStaged, window: &mut Window, cx: &mut Context<Self>) {
        (self.changes_panel).update(cx, |panel, cx| panel.commit_staged(window, cx));
    }

    /// Esc takes back the question Abort or Delete asks.
    fn disarm(&mut self, _: &Disarm, _: &mut Window, cx: &mut Context<Self>) {
        if self.disarm_delete(cx) {
            return;
        }
        if !(self.changes_panel).update(cx, |panel, cx| panel.disarm_abort(cx)) {
            cx.propagate();
        }
    }

    /// Puts the cursor on `line` of the editor's file, counted from zero, and focuses the editor,
    /// as the palette's `line:` does.
    pub(crate) fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.half
            .editor
            .update(cx, |editor, cx| editor.go_to_line(line, window, cx));
        window.focus(&self.half.editor.focus_handle(cx), cx);
    }

    /// Shows the Changes panel with the commit message focused, as the palette's Commit does.
    pub(crate) fn focus_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.focus_message(window, cx));
    }

    /// Shows `panel` beside the rail, or answers with a notice for one with nothing in it yet.
    pub fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match panel {
            Panel::Changes | Panel::Files => {
                self.panel = panel;
                self.show_panel_editor_mode(cx);
                self.show_first_if_none(cx);
                cx.notify();
            }
            Panel::PullRequests => self.use_control(Control::Panel(panel), cx),
        }
    }

    /// Shows `panel`, as clicking it on the rail does. Changes also brings the main view back on
    /// the first change after the user closed every tab.
    fn press_rail(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel == Panel::Changes {
            self.emptied = false;
        }
        self.show_panel(panel, cx);
    }

    fn filter_files(&mut self, _: &FilterFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(Panel::Files, cx);
        self.files_panel.focus_filter(window, cx);
    }

    /// The panels on the rail, those with nothing in them yet answering with a notice, and the
    /// gear at the foot.
    fn rail(&self, cx: &mut Context<Self>) -> Rail {
        let items = Panel::VARIANTS
            .iter()
            .map(|panel| RailItem {
                icon: panel.icon(),
                name: panel.name().into(),
                dimmed: false,
            })
            .collect();
        let notices = self.notice.read(cx);
        let notice = Panel::VARIANTS.iter().find_map(|&panel| {
            let control = Control::Panel(panel);
            let tooltip = notices.tooltip(control)?;
            Some((
                panel.index(),
                notices.tone(control),
                tooltip.into_any_element(),
            ))
        });
        Rail::new(items, self.panel.index())
            .hovered(self.rail_hovered)
            .notice(notice)
            .tools([rail_gear(
                false,
                false,
                self.gear_hovered,
                |view: &mut Self, hovered| view.gear_hovered = hovered,
                cx,
            )])
            .on_select(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.press_rail(Panel::VARIANTS[index], cx)
            }))
            .on_hover(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.rail_hovered = index;
                cx.notify();
            }))
    }
}

impl EventEmitter<GearClicked> for ProjectView {}

/// A control would change the repository, which isn't trusted. The window asks for trust.
pub(crate) struct TrustWanted;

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

/// The change to the file `key` names in `state`. An uncommitted file with no changes, opened from
/// the Files panel, has an empty one.
fn file_change(state: &WorktreeState, key: &FileKey) -> Option<FileChange> {
    if let Some(change) = state.changes().and_then(|changes| changes.find(key)) {
        return Some(change.clone());
    }
    let listed = (state.files()).is_some_and(|files| files.files.contains(&key.path));
    (key.source == Source::Uncommitted && listed).then(|| FileChange {
        path: key.path.clone(),
        renamed_from: None,
        index: None,
        worktree: None,
        added: 0,
        removed: 0,
        symbols: Vec::new(),
    })
}

impl Focusable for ProjectView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProjectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.rail(cx))
            .child({
                let panel = match self.panel {
                    Panel::Files => {
                        // None of the Changes panel's controls are drawn to claim.
                        (self.changes_panel).update(cx, |panel, _| panel.release_claims());
                        self.render_files_panel(window, cx).into_any_element()
                    }
                    _ => {
                        let selected = self.selected().cloned();
                        let symbol = self.half.selected_symbol;
                        (self.changes_panel)
                            .update(cx, |panel, _| panel.set_selected(selected, symbol));
                        self.changes_panel.clone().into_any_element()
                    }
                };
                self.side_panel(panel, window, cx)
            })
            .child(self.render_main_view(cx))
            .children(self.closed_terminals(window, cx))
            .children(self.unsaved_close_dialog(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
        VisualTestContext, point,
    };
    use std::time::Duration;

    use model::{
        GitBackend, Origin, Staging, Trust,
        fixtures::{self, FailingRead, FakeGit, RefusedWrite, TARKKA, TARKKA_ROOT},
    };

    use super::{
        changes_panel::{TOOLTIP_DELAY, in_view},
        split::Side,
        tree_menu::TreeMenu,
        *,
    };
    use crate::{
        popover::PopoverHost, test_support::ProjectWindow, text_editing::TextEditing as _,
    };

    /// A window on the tarkka sample's view, with the fake Git it reads.
    async fn project_window(cx: &mut TestAppContext) -> ProjectWindow<'_> {
        project_window_on(FakeGit::default(), cx).await
    }

    /// [`project_window`] reading `git`.
    async fn project_window_on(git: FakeGit, cx: &mut TestAppContext) -> ProjectWindow<'_> {
        crate::test_support::project_window_on(git, TARKKA_ROOT, cx).await
    }

    fn changes(projects: &Entity<Projects>, cx: &mut VisualTestContext) -> Arc<Changes> {
        projects.read_with(cx, |projects, cx| {
            projects
                .changes(Path::new(TARKKA_ROOT), cx)
                .unwrap()
                .clone()
        })
    }

    fn type_message(view: &Entity<ProjectView>, text: &str, cx: &mut VisualTestContext) {
        in_view(view, cx).update(cx, |panel, cx| {
            (panel.message()).update(cx, |message, cx| message.set_text(text.to_owned(), cx))
        });
    }

    fn press_commit(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| {
            view.commit_staged(&CommitStaged, window, cx)
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn staging_outside_tarkka_shows_when_the_window_is_focused_again(
        cx: &mut TestAppContext,
    ) {
        let (_, projects, git, cx) = project_window(cx).await;
        let root = Path::new(TARKKA_ROOT);
        let unstaged = changes(&projects, cx);
        let unstaged = unstaged.uncommitted.iter();
        let path = unstaged
            .filter(|file| file.staging() == Staging::Unstaged)
            .map(|file| file.path.clone())
            .next()
            .unwrap();
        let staging =
            |cx: &mut VisualTestContext| changes(&projects, cx).file(&path).unwrap().staging();

        cx.deactivate_window();
        git.set_staged(root, Trust::Trusted, std::slice::from_ref(&path), true)
            .unwrap();
        cx.run_until_parked();
        assert_eq!(staging(cx), Staging::Unstaged);

        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert_eq!(staging(cx), Staging::Staged);
    }

    #[gpui::test]
    async fn ctrl_shift_c_copies_the_hovered_path_and_says_so(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
        let rem = cx.update(|window, _| window.rem_size());
        let at = |x: f32, y: f32| point(theme::dp(x).to_pixels(rem), theme::dp(y).to_pixels(rem));
        // Walks the pointer down the panel until it rests on a file.
        let panel = in_view(&view, cx);
        let hovered = (0..100).find_map(|step| {
            cx.simulate_mouse_move(at(120., step as f32 * 8.), None, Modifiers::none());
            panel.read_with(cx, |panel, _| panel.hovered().cloned())
        });
        let path = hovered.expect("the sample lists uncommitted files").path;
        cx.executor().advance_clock(TOOLTIP_DELAY);
        cx.run_until_parked();

        cx.simulate_keystrokes(&crate::test_support::secondary("shift-c"));
        cx.run_until_parked();
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied, Some(path.display().to_string()));
        panel.read_with(cx, |panel, _| {
            assert!(panel.says_copied(), "the tooltip says the path was copied");
        });
    }

    #[gpui::test]
    async fn ctrl_enter_commits_whats_staged_and_clears_the_message(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        let staged = changes(&projects, cx).staged_count();
        assert!(staged > 0, "the sample stages some files");
        type_message(&view, "Commit from the view", cx);

        press_commit(&view, cx);
        let after = changes(&projects, cx);
        assert_eq!(after.commits[0].title, "Commit from the view");
        assert_eq!(after.commits[0].files.len(), staged);
        view.read_with(cx, |view, cx| {
            let panel = view.changes_panel.read(cx);
            assert!(panel.message().read(cx).text().is_empty());
            assert!(!panel.is_running(Control::Commit, cx));
            assert_eq!(
                view.notice_on(Control::Commit, cx).unwrap().title,
                "Committed"
            );
        });
    }

    #[gpui::test]
    async fn a_stash_sets_every_file_aside_and_pop_brings_them_back(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        view.update(cx, |view, _| assert!(view.selected().is_some()));
        let paths = |changes: &Changes| -> Vec<_> {
            let files = changes.uncommitted.iter();
            files.map(|file| file.path.clone()).collect()
        };
        let before = paths(&changes(&projects, cx));

        view.update(cx, |view, cx| view.stash(cx));
        cx.run_until_parked();
        let stashed = changes(&projects, cx);
        assert_eq!(paths(&stashed), Vec::<PathBuf>::new());
        view.update(cx, |view, _| assert_eq!(view.selected(), None));
        let sha = stashed.stashes_on("feat/command-palette").next().unwrap();
        let sha = sha.sha.clone();
        view.update(cx, |view, cx| {
            view.stash(cx);
            let notice = view.notice_on(Control::Stash, cx).unwrap();
            assert_eq!(notice.title, "Nothing to stash");
            view.use_stash(StashVerb::Pop, sha, cx);
        });
        cx.run_until_parked();
        let popped = changes(&projects, cx);
        assert_eq!(paths(&popped), before);
        assert_eq!(popped.stashes, []);
    }

    #[gpui::test]
    async fn ctrl_enter_without_a_message_commits_nothing(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        let before = changes(&projects, cx).commits.len();
        type_message(&view, "  ", cx);

        press_commit(&view, cx);
        assert_eq!(changes(&projects, cx).commits.len(), before);
        view.read_with(cx, |view, cx| {
            let notice = view.notice_on(Control::Commit, cx).unwrap();
            assert_eq!(notice.title, "Write a commit message first");
        });
    }

    #[gpui::test]
    async fn push_sends_every_commit_and_shows_busy_until_git_answers(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        assert!(changes(&projects, cx).ahead_of_upstream() > 0);

        view.update(cx, |view, cx| {
            view.sync(Control::Push, cx);
            assert!(view.changes_panel.read(cx).is_running(Control::Push, cx));
        });
        cx.run_until_parked();
        assert_eq!(changes(&projects, cx).ahead_of_upstream(), 0);
        view.read_with(cx, |view, cx| {
            assert!(!view.changes_panel.read(cx).is_running(Control::Push, cx));
            assert_eq!(view.notice_on(Control::Push, cx).unwrap().title, "Pushed");
        });
    }

    #[gpui::test]
    async fn a_push_outlives_the_view_that_started_it(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        let project = view.read_with(cx, |view, _| view.project);
        // Another view on the same worktree, as a window switching worktree drops.
        let starter = cx.update(|window, cx| {
            cx.new(|cx| ProjectView::new(projects.clone(), project, TARKKA_ROOT.into(), window, cx))
        });
        starter.update(cx, |starter, cx| starter.sync(Control::Push, cx));
        drop(starter);
        let running = |view: &ProjectView, cx: &App| {
            view.changes_panel.read(cx).is_running(Control::Push, cx)
        };
        view.read_with(cx, |view, cx| assert!(running(view, cx)));

        cx.run_until_parked();
        assert_eq!(changes(&projects, cx).ahead_of_upstream(), 0);
        view.read_with(cx, |view, cx| {
            assert!(!running(view, cx));
            assert_eq!(view.notice_on(Control::Push, cx).unwrap().title, "Pushed");
        });
    }

    #[gpui::test]
    async fn try_again_reads_the_changes_a_failed_read_left_out(cx: &mut TestAppContext) {
        let failing = FakeGit::failing(FailingRead::Changes);
        let (view, projects, git, cx) = project_window_on(failing, cx).await;
        let root = Path::new(TARKKA_ROOT);
        let load = |cx: &mut VisualTestContext| {
            projects.read_with(cx, |projects, cx| {
                let state = projects.read_worktree(root, cx)?;
                state.changes_load().cloned()
            })
        };
        assert!(matches!(load(cx), Some(Load::Failed(_))));

        git.fail(None);
        in_view(&view, cx).update(cx, |panel, cx| panel.read_changes(cx));
        cx.run_until_parked();
        assert!(matches!(load(cx), Some(Load::Ready(_))));
        let selected = view.read_with(cx, |view, _| view.selected().cloned());
        assert!(selected.is_some(), "the first file wasn't selected");
    }

    #[gpui::test]
    fn a_view_waits_for_the_read_already_loading(cx: &mut TestAppContext) {
        crate::test_support::init(cx);
        let projects = cx.new(|cx| fixtures::loading_projects(cx));
        let (_, cx) = cx.add_window_view(|window, cx| {
            ProjectView::new(projects.clone(), TARKKA, TARKKA_ROOT.into(), window, cx)
        });
        cx.run_until_parked();
        let load = projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(Path::new(TARKKA_ROOT), cx)?;
            state.changes_load().cloned()
        });
        assert!(matches!(load, Some(Load::Loading)), "a second read started");
    }

    #[gpui::test]
    async fn dragging_the_panel_edge_resizes_it_and_a_double_click_resets_it(
        cx: &mut TestAppContext,
    ) {
        let (view, _, _, cx) = project_window(cx).await;
        let width = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.panel_width());
        let rem = cx.update(|window, _| window.rem_size());
        let edge = cx.debug_bounds("panel-edge").unwrap();
        let start = edge.center();
        let farther = |by: f32| start + point(theme::dp(by).to_pixels(rem), Pixels::ZERO);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        // The first move past GPUI's threshold starts the drag, and the next moves the edge.
        cx.simulate_mouse_move(farther(10.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(farther(40.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(farther(40.), MouseButton::Left, Modifiers::none());
        let moved = farther(40.).x - edge.right();
        assert_eq!(width(cx), PANEL + Dp::from_pixels(moved, rem));

        let edge = cx.debug_bounds("panel-edge").unwrap().center();
        for click_count in [1, 2] {
            cx.simulate_event(MouseDownEvent {
                position: edge,
                button: MouseButton::Left,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(MouseUpEvent {
                position: edge,
                button: MouseButton::Left,
                modifiers: Modifiers::none(),
                click_count,
            });
        }
        assert_eq!(width(cx), PANEL);
    }

    fn editor_mode(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Mode {
        view.read_with(cx, |view, cx| view.half.editor.read(cx).mode())
    }

    fn open_from_files(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| {
            view.show_panel(Panel::Files, cx);
            view.open_file(fixtures::LANGUAGE_SAMPLE.into(), cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn a_file_opened_from_the_files_panel_shows_plain(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        open_from_files(&view, cx);
        view.read_with(cx, |view, cx| {
            let document = view
                .half
                .editor
                .read(cx)
                .document()
                .expect("the file opened");
            assert_eq!(
                document.read(cx).key().path,
                Path::new(fixtures::LANGUAGE_SAMPLE)
            );
        });
        assert_eq!(editor_mode(&view, cx), Mode::Plain);
    }

    #[gpui::test]
    async fn a_file_opened_from_the_files_panel_of_a_new_project_shows_plain(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = new_project_window(cx);
        view.update(cx, |view, cx| {
            view.open_file(fixtures::LANGUAGE_SAMPLE.into(), cx)
        });
        cx.run_until_parked();
        assert_eq!(editor_mode(&view, cx), Mode::Plain);
    }

    #[gpui::test]
    async fn both_halves_show_the_mode_of_the_shown_panel(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        for index in [1, 2] {
            let key = uncommitted(&view, index, cx);
            view.update(cx, |view, cx| view.select(key, None, cx));
        }
        cx.run_until_parked();
        view.update_in(cx, |view, window, cx| {
            view.split_tab(0, Side::Right, window, cx)
        });
        view.update(cx, |view, cx| view.show_panel(Panel::Files, cx));
        let modes = view.update(cx, |view, cx| {
            let mut modes = Vec::new();
            view.in_each_half(|view| modes.push(view.half.editor.read(cx).mode()));
            modes
        });
        assert_eq!(modes, [Mode::Plain; 2]);
    }

    #[gpui::test]
    async fn each_panel_keeps_the_mode_picked_in_it(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        open_from_files(&view, cx);
        view.update(cx, |view, cx| view.set_editor_mode(Mode::File, cx));
        view.update(cx, |view, cx| view.show_panel(Panel::Changes, cx));
        assert_eq!(editor_mode(&view, cx), Mode::Changes);

        view.update(cx, |view, cx| view.set_editor_mode(Mode::Plain, cx));
        view.update(cx, |view, cx| view.show_panel(Panel::Files, cx));
        assert_eq!(editor_mode(&view, cx), Mode::File);
        view.update(cx, |view, cx| view.show_panel(Panel::Changes, cx));
        assert_eq!(editor_mode(&view, cx), Mode::Plain);
    }

    #[gpui::test]
    async fn a_definition_in_another_file_opens_it_with_the_cursor_there(cx: &mut TestAppContext) {
        let (view, _, git, cx) = project_window(cx).await;
        let key = FileKey {
            source: Source::Uncommitted,
            path: fixtures::LANGUAGE_SAMPLE.into(),
        };
        let editor = view.read_with(cx, |view, _| view.half.editor.clone());
        let model::Version::Text(text) = git.read_file(Path::new(TARKKA_ROOT), &key.path).unwrap()
        else {
            panic!("the sample is text");
        };
        let offset = text.find("fn shorten").unwrap() + "fn ".len();
        editor.update_in(cx, |editor, window, cx| {
            let definition = model::Definition {
                path: key.path.clone(),
                offset,
            };
            editor.show_definition(definition, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |view, _| view.selected().cloned()),
            Some(key.clone())
        );
        editor.read_with(cx, |editor, cx| {
            assert_eq!(editor.document().unwrap().read(cx).key(), &key);
            assert_eq!(editor.selection().cursor(), offset);
        });
    }

    /// Presses Ctrl N in `view`, types `name` and presses Enter.
    fn name_new_file(view: &Entity<ProjectView>, name: &str, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
        cx.simulate_keystrokes(&crate::test_support::secondary("n"));
        cx.simulate_input(name);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    fn new_file_folder(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<PathBuf> {
        view.read_with(cx, |view, _| {
            let row = view.files_panel.new_file.as_ref();
            row.map(|row| row.folder.clone())
        })
    }

    #[gpui::test]
    async fn ctrl_n_creates_a_file_beside_the_open_one_and_opens_it(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        let open = view.read_with(cx, |view, _| view.selected().cloned().unwrap().path);
        let folder = open.parent().unwrap().to_path_buf();
        view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
        cx.simulate_keystrokes(&crate::test_support::secondary("n"));
        assert_eq!(new_file_folder(&view, cx), Some(folder.clone()));

        cx.simulate_input("rows/new.rs");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let path = folder.join("rows/new.rs");
        let listed = projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(Path::new(TARKKA_ROOT), cx).unwrap();
            let files = state.files().unwrap();
            files.files.contains(&path)
        });
        assert!(listed, "the tree doesn't list {}", path.display());
        let status = changes(&projects, cx).file(&path).map(FileChange::status);
        assert_eq!(status, Some(model::FileStatus::Untracked));
        assert_eq!(new_file_folder(&view, cx), None, "the row stayed open");
        let editor = view.read_with(cx, |view, _| view.half.editor.clone());
        editor.read_with(cx, |editor, cx| {
            let document = editor.document().expect("the new file opened");
            assert_eq!(document.read(cx).key().path, path);
        });
    }

    #[gpui::test]
    async fn a_name_thats_taken_keeps_the_row_open_and_escape_closes_it(cx: &mut TestAppContext) {
        let (view, _, git, cx) = project_window(cx).await;
        let open = view.read_with(cx, |view, _| view.selected().cloned().unwrap().path);
        let text = git.read_file(Path::new(TARKKA_ROOT), &open).unwrap();

        name_new_file(&view, &open.file_name().unwrap().to_string_lossy(), cx);
        assert!(new_file_folder(&view, cx).is_some(), "the row closed");
        view.read_with(cx, |view, cx| {
            let notice = view
                .notice_on(Control::NewFile, cx)
                .expect("no notice says why");
            assert_eq!(notice.title, "Couldn't create file");
        });
        assert_eq!(git.read_file(Path::new(TARKKA_ROOT), &open).unwrap(), text);

        cx.simulate_keystrokes("escape");
        assert_eq!(new_file_folder(&view, cx), None);
        view.read_with(cx, |view, cx| {
            assert!(view.notice.read(cx).shown().is_none())
        });
    }

    #[gpui::test]
    async fn a_file_the_tree_doesnt_list_yet_is_refused_by_the_backend(cx: &mut TestAppContext) {
        let (view, _, git, cx) = project_window(cx).await;
        let open = view.read_with(cx, |view, _| view.selected().cloned().unwrap().path);
        let unlisted = open.parent().unwrap().join("unlisted.rs");
        git.write_file(Path::new(TARKKA_ROOT), &unlisted, "kept\n")
            .unwrap();

        name_new_file(&view, "unlisted.rs", cx);
        assert!(new_file_folder(&view, cx).is_some(), "the row closed");
        view.read_with(cx, |view, cx| {
            let notice = view
                .notice_on(Control::NewFile, cx)
                .expect("no notice says why");
            assert_eq!(notice.title, "Couldn't create file");
            assert_eq!(notice.origin, Origin::Git);
        });
        let kept = git.read_file(Path::new(TARKKA_ROOT), &unlisted).unwrap();
        assert_eq!(kept, model::Version::Text("kept\n".into()));
    }

    #[gpui::test]
    async fn the_tree_menu_names_a_new_file_in_the_folder_clicked_or_beside_the_file(
        cx: &mut TestAppContext,
    ) {
        let (view, _, _, cx) = project_window(cx).await;
        for (path, folder, expected) in [
            ("crates/theme/src", true, "crates/theme/src"),
            ("crates/theme/src/colors.rs", false, "crates/theme/src"),
        ] {
            view.update_in(cx, |view, window, cx| {
                view.open_tree_menu(path.into(), folder, Point::default(), window, cx);
                view.pick(0, window, cx);
            });
            assert_eq!(
                new_file_folder(&view, cx),
                Some(expected.into()),
                "from {path}"
            );
        }
    }

    /// Right-clicks down the Files panel until a row opens the menu on itself, and returns its
    /// path. The space under the rows opens it on the root, which is closed and passed over.
    fn right_click_a_row(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> PathBuf {
        let rem = cx.update(|window, _| window.rem_size());
        let at = |y: f32| point(theme::dp(120.).to_pixels(rem), theme::dp(y).to_pixels(rem));
        (0..100)
            .find_map(|step| {
                let position = at(step as f32 * 8.);
                cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
                cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
                cx.run_until_parked();
                let path = view.read_with(cx, |view, _| {
                    view.files_panel.menu.key().map(|menu| menu.path.clone())
                });
                view.update_in(cx, |view, window, cx| {
                    if path
                        .as_ref()
                        .is_some_and(|path| path.as_os_str().is_empty())
                    {
                        PopoverHost::<TreeMenu>::close_popover(view, window, cx)
                    }
                });
                path.filter(|path| !path.as_os_str().is_empty())
            })
            .expect("no row opened the menu")
    }

    #[gpui::test]
    async fn copy_path_copies_the_path_of_the_row_right_clicked(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        view.update(cx, |view, cx| view.show_panel(Panel::Files, cx));
        let path = right_click_a_row(&view, cx);
        view.update_in(cx, |view, window, cx| view.pick(1, window, cx));
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied, Some(path.display().to_string()));
        view.read_with(cx, |view, _| assert!(view.files_panel.menu.key().is_none()));
    }

    /// Makes the window active and draws it, as a window the user is looking at.
    fn activate(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        cx.update(|window, _| window.activate_window());
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    /// How many notices are toasting, and how many errors are held for the badge.
    fn toasts_and_errors(cx: &mut VisualTestContext) -> (usize, usize) {
        let notices = cx.update(|_, cx| model::Notices::global(cx));
        notices.read_with(cx, |notices, _| {
            (notices.toasts().len(), notices.counts().0)
        })
    }

    /// The tarkka sample, in which Git refuses `write`.
    async fn refusing(
        write: RefusedWrite,
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectView>, &mut VisualTestContext) {
        let git = FakeGit::default();
        git.refuse_writes(Some(write));
        let (view, _, _, cx) = project_window_on(git, cx).await;
        (view, cx)
    }

    /// Starts Git work with `start` and waits for its answer.
    fn answer(
        view: &Entity<ProjectView>,
        cx: &mut VisualTestContext,
        start: impl FnOnce(&mut ProjectView, &mut Context<ProjectView>),
    ) {
        view.update(cx, start);
        cx.run_until_parked();
    }

    fn push(view: &mut ProjectView, cx: &mut Context<ProjectView>) {
        view.sync(Control::Push, cx)
    }

    fn claims(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> usize {
        in_view(view, cx).read_with(cx, |panel, _| panel.claim_count())
    }

    #[gpui::test]
    async fn a_refused_push_says_why_on_its_button(cx: &mut TestAppContext) {
        let (view, cx) = refusing(RefusedWrite::Push, cx).await;
        activate(&view, cx);

        answer(&view, cx, push);
        view.read_with(cx, |view, cx| {
            let notice = view.notice_on(Control::Push, cx).unwrap();
            assert_eq!(notice.title, "Couldn't push");
            assert!(!view.changes_panel.read(cx).is_running(Control::Push, cx));
        });
        // The button already says why, so the failure goes to the badge without a toast.
        assert_eq!(toasts_and_errors(cx), (0, 1));
    }

    #[gpui::test]
    async fn a_refused_push_in_a_window_never_active_toasts(cx: &mut TestAppContext) {
        let (view, cx) = refusing(RefusedWrite::Push, cx).await;
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();

        answer(&view, cx, push);
        let shown = view.read_with(cx, |view, cx| view.notice_on(Control::Push, cx).cloned());
        assert_eq!(shown.unwrap().title, "Couldn't push");
        assert_eq!(toasts_and_errors(cx), (1, 1));
    }

    #[gpui::test]
    async fn a_window_that_loses_focus_lets_go_of_its_claims(cx: &mut TestAppContext) {
        let (view, cx) = refusing(RefusedWrite::Push, cx).await;
        activate(&view, cx);
        assert!(claims(&view, cx) > 0);

        cx.deactivate_window();
        cx.run_until_parked();
        assert_eq!(claims(&view, cx), 0);
        answer(&view, cx, push);
        assert_eq!(toasts_and_errors(cx), (1, 1));
    }

    #[gpui::test]
    async fn a_refused_push_from_the_palette_with_the_files_panel_open_toasts(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = refusing(RefusedWrite::Push, cx).await;
        view.update(cx, |view, cx| view.show_panel(Panel::Files, cx));
        activate(&view, cx);

        answer(&view, cx, push);
        assert_eq!(toasts_and_errors(cx), (1, 1));
    }

    #[gpui::test]
    async fn a_refused_push_and_a_fetch_just_after_both_show(cx: &mut TestAppContext) {
        let (view, cx) = refusing(RefusedWrite::Push, cx).await;
        activate(&view, cx);

        answer(&view, cx, push);
        cx.executor().advance_clock(Duration::from_millis(200));
        answer(&view, cx, |view, cx| view.sync(Control::Fetch, cx));
        view.read_with(cx, |view, cx| {
            assert_eq!(
                view.notice_on(Control::Push, cx).unwrap().title,
                "Couldn't push"
            );
            assert_eq!(view.notice_on(Control::Fetch, cx).unwrap().title, "Fetched");
        });
        assert_eq!(toasts_and_errors(cx), (0, 1));
    }

    #[gpui::test]
    #[expect(clippy::disallowed_methods, reason = "a window's size is in pixels")]
    async fn a_refused_stash_with_its_button_scrolled_away_toasts(cx: &mut TestAppContext) {
        let (view, cx) = refusing(RefusedWrite::Stash, cx).await;
        // Short enough that the timeline scrolls.
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(300.)));
        activate(&view, cx);
        let before = claims(&view, cx);

        view.update(cx, |view, cx| {
            view.changes_panel.read(cx).scroll_timeline_to_end();
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            claims(&view, cx),
            before - 1,
            "the Stash button still claims"
        );
        answer(&view, cx, |view, cx| view.stash(cx));
        assert_eq!(toasts_and_errors(cx), (1, 1));
    }

    fn uncommitted(
        view: &Entity<ProjectView>,
        index: usize,
        cx: &mut VisualTestContext,
    ) -> FileKey {
        view.read_with(cx, |view, cx| FileKey {
            source: Source::Uncommitted,
            path: view.changes(cx).uncommitted[index].path.clone(),
        })
    }

    fn select(view: &Entity<ProjectView>, key: &FileKey, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| view.select(key.clone(), None, cx));
        cx.run_until_parked();
    }

    fn open_tabs(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Vec<FileKey> {
        view.read_with(cx, |view, _| {
            let files = view.half.tabs.iter().filter_map(|tab| match tab {
                Tab::File(tab) => Some(tab.key.clone()),
                Tab::Item(_) => None,
            });
            files.collect()
        })
    }

    /// The file the editor shows.
    fn shown(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<FileKey> {
        view.read_with(cx, |view, cx| {
            let document = view.half.editor.read(cx).document()?;
            Some(document.read(cx).key().clone())
        })
    }

    fn middle_click_tab(index: usize, cx: &mut VisualTestContext) {
        let name = ["tab-0", "tab-1", "tab-2"][index];
        let tab = cx.debug_bounds(name).expect("the tab is drawn");
        cx.simulate_mouse_down(tab.center(), MouseButton::Middle, Modifiers::none());
        cx.simulate_mouse_up(tab.center(), MouseButton::Middle, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn selecting_a_file_thats_open_goes_to_its_tab(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
        select(&view, &second, cx);
        select(&view, &first, cx);
        assert_eq!(open_tabs(&view, cx), [first.clone(), second]);
        assert_eq!(shown(&view, cx), Some(first));
    }

    #[gpui::test]
    async fn a_tab_shows_its_file_where_the_editor_left_it(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
        let editor = view.read_with(cx, |view, _| view.half.editor.clone());
        let place = |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.place());
        editor.update_in(cx, |editor, window, cx| {
            window.focus(&editor.focus_handle(cx), cx)
        });
        cx.simulate_keystrokes("down down");
        let left = place(cx);
        select(&view, &second, cx);
        assert_ne!(place(cx), left);
        select(&view, &first, cx);
        assert_eq!(place(cx), left);
    }

    #[gpui::test]
    async fn a_middle_clicked_tab_lets_its_document_close(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
        select(&view, &second, cx);
        let open = |view: &Entity<ProjectView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| {
                view.worktree_state.read(cx).document(&first).is_some()
            })
        };
        assert!(open(&view, cx), "its tab holds the first file");

        middle_click_tab(0, cx);
        assert_eq!(open_tabs(&view, cx), vec![second.clone()]);
        assert!(!open(&view, cx), "nothing holds the first file");
        assert_eq!(shown(&view, cx), Some(second));
    }

    struct Note;

    impl Render for Note {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl TabItem for Note {
        fn label(&self, _: &App) -> SharedString {
            "Note".into()
        }

        fn icon(&self) -> IconName {
            IconName::ScrollText
        }
    }

    #[gpui::test]
    async fn a_tab_of_another_kind_shows_until_a_file_is_selected(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        let first = uncommitted(&view, 0, cx);
        view.update(cx, |view, cx| {
            let note = cx.new(|_| Note);
            view.open_tab(note, cx)
        });
        assert_eq!(view.read_with(cx, |view, _| view.selected().cloned()), None);
        assert_eq!(shown(&view, cx), None);

        select(&view, &first, cx);
        assert_eq!(view.read_with(cx, |view, _| view.half.tabs.len()), 2);
        assert_eq!(shown(&view, cx), Some(first));
    }

    #[gpui::test]
    async fn closing_the_shown_tab_shows_the_one_shown_before(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        let keys: Vec<_> = (0..3).map(|index| uncommitted(&view, index, cx)).collect();
        // The first file opens with the view, so the tabs are the first, third and second.
        select(&view, &keys[2], cx);
        select(&view, &keys[1], cx);
        middle_click_tab(2, cx);
        assert_eq!(shown(&view, cx), Some(keys[2].clone()));
    }

    #[gpui::test]
    async fn closing_the_last_tab_leaves_the_main_view_empty_until_a_file_is_selected(
        cx: &mut TestAppContext,
    ) {
        let (view, _, _, cx) = project_window(cx).await;
        let second = uncommitted(&view, 1, cx);
        middle_click_tab(0, cx);
        assert_eq!(shown(&view, cx), None);
        // Changes read again don't open the first one in its place.
        view.update(cx, |view, cx| view.follow_projects(cx));
        assert_eq!(shown(&view, cx), None);
        select(&view, &second, cx);
        assert_eq!(open_tabs(&view, cx), vec![second.clone()]);
        assert_eq!(shown(&view, cx), Some(second));
    }

    /// A view on a project as it opens, before any panel is picked.
    fn new_project_window(
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectView>, &mut VisualTestContext) {
        crate::test_support::init(cx);
        let projects = cx.new(|cx| fixtures::projects(cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            ProjectView::new(projects.clone(), TARKKA, TARKKA_ROOT.into(), window, cx)
        });
        cx.run_until_parked();
        (view, cx)
    }

    #[gpui::test]
    async fn a_project_opens_on_the_files_panel_with_nothing_shown(cx: &mut TestAppContext) {
        let (view, cx) = new_project_window(cx);
        view.read_with(cx, |view, _| assert_eq!(view.panel, Panel::Files));
        assert_eq!(shown(&view, cx), None);

        view.update(cx, |view, cx| view.show_panel(Panel::Changes, cx));
        cx.run_until_parked();
        assert_eq!(shown(&view, cx), Some(uncommitted(&view, 0, cx)));
    }

    #[gpui::test]
    async fn only_changes_on_the_rail_brings_back_the_first_change_once_every_tab_is_closed(
        cx: &mut TestAppContext,
    ) {
        let (view, _, _, cx) = project_window(cx).await;
        let first = uncommitted(&view, 0, cx);
        middle_click_tab(0, cx);
        for panel in [Panel::PullRequests, Panel::Files] {
            view.update(cx, |view, cx| view.press_rail(panel, cx));
            cx.run_until_parked();
            assert_eq!(shown(&view, cx), None, "{panel:?} brought it back");
        }
        view.update(cx, |view, cx| view.press_rail(Panel::Changes, cx));
        cx.run_until_parked();
        assert_eq!(shown(&view, cx), Some(first));
    }

    #[gpui::test]
    async fn a_commit_closes_the_tabs_of_the_files_it_took(cx: &mut TestAppContext) {
        let (view, projects, _, cx) = project_window(cx).await;
        let count = changes(&projects, cx).uncommitted.len();
        for index in 0..count {
            let key = uncommitted(&view, index, cx);
            select(&view, &key, cx);
        }
        open_from_files(&view, cx);
        type_message(&view, "Commit from the view", cx);
        press_commit(&view, cx);

        let left = changes(&projects, cx);
        let unchanged = PathBuf::from(fixtures::LANGUAGE_SAMPLE);
        let open = open_tabs(&view, cx);
        assert!(open.len() < count, "the commit took some files");
        assert!(
            open.iter().any(|key| key.path == unchanged),
            "a file it never changed stays"
        );
        for key in open.iter().filter(|key| key.path != unchanged) {
            assert!(
                left.find(key).is_some(),
                "{key:?} was committed but its tab stayed"
            );
        }
    }

    fn set_tabs(mode: TabsMode, cx: &mut VisualTestContext) {
        cx.update(|_, cx| TABS.set(mode, cx));
    }

    #[gpui::test]
    async fn in_preview_the_next_file_takes_the_preview_tab_until_its_typed_in(
        cx: &mut TestAppContext,
    ) {
        let (view, _, _, cx) = project_window(cx).await;
        set_tabs(TabsMode::Preview, cx);
        let keys: Vec<_> = (0..4).map(|index| uncommitted(&view, index, cx)).collect();
        select(&view, &keys[1], cx);
        select(&view, &keys[2], cx);
        assert_eq!(open_tabs(&view, cx), vec![keys[0].clone(), keys[2].clone()]);

        view.update(cx, |view, cx| {
            let document = view.worktree_state.read(cx).document(&keys[2]).unwrap();
            document.update(cx, |document, cx| document.edit(0..0, "// ", cx));
        });
        select(&view, &keys[3], cx);
        let kept = vec![keys[0].clone(), keys[2].clone(), keys[3].clone()];
        assert_eq!(open_tabs(&view, cx), kept);
    }

    #[gpui::test]
    async fn with_tabs_off_a_file_takes_the_place_of_the_one_shown(cx: &mut TestAppContext) {
        let (view, _, _, cx) = project_window(cx).await;
        set_tabs(TabsMode::Off, cx);
        let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
        select(&view, &second, cx);
        assert_eq!(open_tabs(&view, cx), vec![second.clone()]);
        let open = view.read_with(cx, |view, cx| {
            view.worktree_state.read(cx).document(&first).is_some()
        });
        assert!(!open, "nothing holds the file shown before");
    }

    /// Picks the `item`th entry of the menu on the tab at `tab`.
    fn pick_from_tab_menu(
        view: &Entity<ProjectView>,
        tab: usize,
        item: usize,
        cx: &mut VisualTestContext,
    ) {
        view.update_in(cx, |view, window, cx| {
            view.open_tab_menu(tab, Point::default(), window, cx);
            view.pick_tab_item(item, window, cx);
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn the_tab_menu_closes_tabs_to_the_right_the_saved_ones_or_the_others(
        cx: &mut TestAppContext,
    ) {
        const OTHERS: usize = 1;
        const TO_THE_RIGHT: usize = 2;
        const SAVED: usize = 3;
        let (view, _, _, cx) = project_window(cx).await;
        let keys: Vec<_> = (0..4).map(|index| uncommitted(&view, index, cx)).collect();
        for key in &keys[1..] {
            select(&view, key, cx);
        }
        view.update(cx, |view, cx| {
            let document = view.worktree_state.read(cx).document(&keys[1]).unwrap();
            document.update(cx, |document, cx| document.edit(0..0, "// ", cx));
        });

        pick_from_tab_menu(&view, 2, TO_THE_RIGHT, cx);
        assert_eq!(open_tabs(&view, cx), keys[..3].to_vec());
        pick_from_tab_menu(&view, 0, SAVED, cx);
        assert_eq!(open_tabs(&view, cx), vec![keys[1].clone()]);
        select(&view, &keys[3], cx);
        pick_from_tab_menu(&view, 1, OTHERS, cx);
        assert_eq!(open_tabs(&view, cx), vec![keys[3].clone()]);
    }
}
