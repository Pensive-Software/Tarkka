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
        #[cfg(test)]
        crate::test_support::check_whole_window();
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
    use gpui::{TestAppContext, VisualTestContext};
    use model::{
        GitBackend as _,
        fixtures::{self, FakeGit, TARKKA_ROOT},
    };

    use super::*;
    use crate::{
        test_support::{ProjectWindow, allow_whole_window},
        text_editing::TextEditing as _,
    };

    /// A window on the tarkka sample's view, with the fake Git it reads.
    async fn project_window(cx: &mut TestAppContext) -> ProjectWindow<'_> {
        crate::test_support::project_window_on(FakeGit::default(), TARKKA_ROOT, cx).await
    }

    /// Stays inline: the sample language server only answers with a definition in the file it's
    /// asked about, so no click reaches one in another file.
    #[gpui::test]
    async fn a_definition_in_another_file_opens_it_with_the_cursor_there(cx: &mut TestAppContext) {
        allow_whole_window();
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

    /// Stays inline: the cursor is drawn only in a focused editor, and every way a flow has back
    /// into the file moves the cursor or leaves the focus outside the editor.
    #[gpui::test]
    async fn a_tab_shows_its_file_where_the_editor_left_it(cx: &mut TestAppContext) {
        allow_whole_window();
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
}
