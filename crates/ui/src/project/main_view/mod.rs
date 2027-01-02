//! The main view beside the panel: its tabs, the editor that shows them, and its halves once it's
//! split. The view around it follows what's picked and shown here through [`MainViewEvent`].

pub(super) mod close_unsaved;
mod conflicts;
mod half;
mod half_view;
mod halves;
mod left;
pub(super) mod markdown_page;
#[cfg(feature = "mocks")]
pub(super) mod mocks;
mod pages;
mod remembered;
mod rendered;
mod run_logs;
pub(super) mod split;
mod tab_drag;
mod tab_menu;
pub(super) mod tabs;
mod terminals;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Window, div,
    prelude::*,
};
use model::{
    Changes, Document, FileKey, Load, OpenTabs, Opened, PullRequestSummary, Source, Unpicked,
};

use self::{
    close_unsaved::UnsavedClose,
    half::Half,
    halves::{Halves, Which},
    left::{Left, LeftFile},
    tab_drag::TabDrag,
    tab_menu::TabMenu,
    tabs::{FileTab, Tab, TabId, TabItem},
};
use super::{
    Panel, TrustWanted,
    rail::PanelRail,
    recent_views::RecentView,
    selected_file::SelectedFile,
    shown_worktree::ShownWorktree,
    tab_options::{TABS, TabsMode},
};
use crate::{
    blame::OpenBlamed,
    editor::{Editor, Mode, OpenDefinition, Place},
    popover::Popover,
    sign_in::SignIn,
    terminal::RunLogView,
};

pub(crate) enum MainViewEvent {
    /// A file was picked in a panel, by its tab, or at a definition.
    Picked(FileKey),
    /// Unstages the file once it's fully staged.
    ToggleStaged(PathBuf),
    /// Goes to the conflict screen, at the file.
    ResolvePicked(PathBuf),
    /// Opens a file a page doesn't have, at a byte of its text where something is defined.
    OpenDefinition(FileKey, usize),
    /// Goes to a pull request, which the list may not have.
    OpenPullRequest(Box<PullRequestSummary>),
    /// The user closed their tabs, rather than something else taking their place.
    ClosedByHand(Vec<RecentView>),
}

/// How the editor shows files beside each panel, until another mode is picked there.
struct Modes {
    files: Mode,
    changes: Mode,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            files: Mode::Plain,
            changes: Mode::Changes,
        }
    }
}

impl Modes {
    fn beside(&mut self, panel: Panel) -> &mut Mode {
        match panel {
            Panel::Files => &mut self.files,
            Panel::Changes | Panel::PullRequests => &mut self.changes,
        }
    }
}

pub(crate) struct MainView {
    worktree: ShownWorktree,
    /// The view's focus, which takes the keyboard when the shown tab offers nothing, and which
    /// menus hand back.
    focus_handle: FocusHandle,
    halves: Halves,
    /// Whether the halves joined since the focus was last lost, which takes it to what's left.
    joined: bool,
    tab_drag: TabDrag,
    tab_menu: Popover<TabMenu>,
    unsaved_close: Popover<UnsavedClose>,
    /// Decides whether the uncommitted changes show beside the Changes panel by themselves.
    unpicked: Unpicked,
    /// Whether tabs were reopened whose files may be gone.
    reopened_unchecked: bool,
    /// The tabs as last remembered.
    remembered: OpenTabs,
    left: Left,
    /// Set once one of its steps has run here.
    sign_in: Option<Entity<SignIn>>,
    rail: Entity<PanelRail>,
    modes: Modes,
    /// The changes whose uncommitted files their page shows, or is reading.
    followed: Arc<Changes>,
    /// The one the half used last shows, which may be read on a page.
    selected_file: Entity<SelectedFile>,
    _subscriptions: [Subscription; 7],
}

impl EventEmitter<MainViewEvent> for MainView {}

impl EventEmitter<TrustWanted> for MainView {}

impl Focusable for MainView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MainView {
    pub(super) fn new(
        worktree: ShownWorktree,
        selected_file: Entity<SelectedFile>,
        rail: Entity<PanelRail>,
        focus_handle: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let half = Half::new(&worktree, window, cx);
        let _subscriptions = [
            cx.observe(&worktree.state, |this, _, cx| this.follow_worktree(cx)),
            cx.observe(&worktree.projects, |this, _, cx| this.follow_worktree(cx)),
            cx.observe_self(|this, cx| {
                this.report_selection(cx);
                this.remember_tabs(cx)
            }),
            cx.observe(&rail, |this, _, cx| this.remember_tabs(cx)),
            Self::join_when_tabs_off(cx),
            Self::refocus_after_join(window, cx),
            Self::follow_failed_runs(window, cx),
        ];
        let mut view = Self {
            worktree,
            focus_handle,
            halves: Halves::new(half),
            joined: false,
            tab_drag: TabDrag::default(),
            tab_menu: Popover::default(),
            unsaved_close: Popover::default(),
            unpicked: Unpicked::default(),
            reopened_unchecked: false,
            remembered: OpenTabs::default(),
            left: Left::default(),
            sign_in: None,
            rail,
            modes: Modes::default(),
            followed: Arc::default(),
            selected_file,
            _subscriptions,
        };
        view.reopen_tabs(window, cx);
        view
    }

    /// Changes read after the view opened show while the Changes panel does, as if they'd been
    /// there from the start.
    fn follow_worktree(&mut self, cx: &mut Context<Self>) {
        self.close_gone_reopened(cx);
        let changes = self.worktree.changes(cx);
        for which in self.halves.each() {
            for tab in self.halves[which].tabs.files_mut() {
                tab.changed |= changes.uncommitted_file(&tab.key).is_some();
            }
            self.show_selected(which, cx);
        }
        self.follow_uncommitted(cx);
        self.show_changes_if_none(cx);
        cx.notify()
    }

    fn report_selection(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown_file(cx);
        (self.selected_file).update(cx, |selected, cx| selected.set(shown, cx));
    }

    /// Shows files the way they're shown beside the panel the rail shows now.
    pub(super) fn follow_panel(&mut self, cx: &mut Context<Self>) {
        self.show_mode(cx);
        self.show_changes_if_none(cx);
        cx.notify();
    }

    /// Picking the same mode again folds a file that got its first changes since it was shown.
    pub(super) fn pick_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        *self.modes.beside(self.rail.read(cx).panel()) = mode;
        for which in self.halves.each() {
            (self.halves[which].editor).update(cx, |editor, cx| editor.set_mode(mode, cx));
        }
    }

    fn show_mode(&mut self, cx: &mut Context<Self>) {
        let mode = *self.modes.beside(self.rail.read(cx).panel());
        for which in self.halves.each() {
            self.halves[which].editor.update(cx, |editor, cx| {
                if editor.mode() != mode {
                    editor.set_mode(mode, cx)
                }
            })
        }
    }

    /// Lets the uncommitted changes show again after the user closed every tab.
    pub(super) fn stop_being_emptied(&mut self) {
        if self.unpicked == Unpicked::ClosedAll {
            self.unpicked = Unpicked::Nothing;
        }
    }

    pub(super) fn show_changes_unless_file(&mut self, cx: &mut Context<Self>) {
        if self.shown_file(cx).is_none() {
            self.open_page(&Source::Uncommitted, cx);
        }
    }

    pub(super) fn close_commit_files(&mut self, commit: &Source, cx: &mut Context<Self>) {
        let undone =
            |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if &tab.key.source == commit);
        self.close_tabs(undone, cx);
        self.close_page(commit, cx);
        self.show_changes_if_none(cx);
        cx.notify();
    }

    /// Redraws as the editor changes, for whether its file has unsaved edits.
    fn follow_editor(editor: &Entity<Editor>, cx: &mut Context<Self>) -> [Subscription; 3] {
        let editing = cx.observe(editor, |_, _, cx| cx.notify());
        let definition = cx.subscribe(editor, |this, editor, OpenDefinition(key), cx| {
            this.halves.use_half_of(&editor);
            this.select(key.clone(), cx);
            this.show_text(cx);
        });
        let blamed = cx.subscribe(editor, |this, editor, open: &OpenBlamed, cx| {
            this.halves.use_half_of(&editor);
            this.open_blamed(open, cx);
        });
        [editing, definition, blamed]
    }

    fn open_blamed(&mut self, open: &OpenBlamed, cx: &mut Context<Self>) {
        match open {
            OpenBlamed::Commit(sha) => {
                self.open_page(&Source::Commit(sha.clone()), cx);
            }
            OpenBlamed::PullRequest(pull) => cx.emit(MainViewEvent::OpenPullRequest(pull.clone())),
        }
    }

    /// Returns the editor of the half used last.
    pub(crate) fn editor(&self) -> &Entity<Editor> {
        &self.halves.used().editor
    }

    pub(super) fn selected(&self) -> Option<&FileKey> {
        self.halves.used().tabs.selected_file().map(|tab| &tab.key)
    }

    /// `None` for a commit's file.
    pub(crate) fn shown_uncommitted(&self, cx: &App) -> Option<PathBuf> {
        self.shown_file(cx)
            .filter(|key| key.source == Source::Uncommitted)
            .map(|key| key.path)
    }

    pub(in crate::project) fn select_uncommitted_path(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.to_path_buf(),
        };
        self.select(key, cx);
    }

    /// Shows the file in its tab if it has one, or in a new tab at the end of the half used last.
    pub(super) fn select(&mut self, key: FileKey, cx: &mut Context<Self>) {
        self.select_at(key, None, cx);
    }

    /// A tab it has already knows how it shows its file, so `left` is for a new one.
    fn select_at(&mut self, key: FileKey, left: Option<LeftFile>, cx: &mut Context<Self>) {
        self.unpicked = Unpicked::Nothing;
        let id = TabId::File(key.clone());
        let which = self.halves.use_half_with(&id);
        let mode = TABS.get_in(self.worktree.scope(), cx);
        match self.halves[which].tabs.position(&id) {
            Some(index) => {
                let tabs = &mut self.halves[which].tabs;
                tabs.select(index);
                // In the other modes the only preview is a README that opened by itself.
                if mode != TabsMode::Preview
                    && let Some(tab) = tabs.file_mut(&key)
                {
                    tab.preview = false;
                }
            }
            None => {
                let changed = self.worktree.changes(cx).uncommitted_file(&key).is_some();
                let preview = mode == TabsMode::Preview;
                let mut tab = FileTab::new(key.clone(), changed, preview);
                match left {
                    Some(left) => left.restore(&mut tab),
                    None => tab.rendered = self.opens_rendered(&key, cx),
                }
                let tab = Tab::File(tab);
                match self.halves[which].tabs.preview() {
                    Some(index) => {
                        self.keep_left(which, index, cx);
                        self.halves[which].tabs.replace(index, tab);
                    }
                    None => {
                        self.halves[which].tabs.push(tab);
                    }
                }
                self.open(key.clone(), cx);
            }
        }
        if mode == TabsMode::Off {
            // One file at a time, so the one shown before lets go of its document.
            let other = |tab: &Tab, cx: &App| match tab {
                Tab::File(file) => file.key != key && !file.unsaved(cx),
                Tab::Item(_) => tab.item_view::<RunLogView>().is_some(),
            };
            self.close_tabs(other, cx);
        }
        // Closing the others may have joined the halves.
        self.show_picked(self.halves.which_used(), cx);
    }

    /// Shows the file with the cursor at `offset`, once it's read.
    pub(super) fn show_definition(
        &mut self,
        key: FileKey,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(key.clone(), cx);
        self.editor().clone().update(cx, |editor, cx| {
            editor.show_definition(key, offset, window, cx)
        });
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Shows the file whose tab was just selected, opening one that isn't yet or that failed.
    fn show_picked(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(tab) = self.halves[which].tabs.selected_file() else {
            return;
        };
        let key = tab.key.clone();
        if tab.unread() || matches!(tab.opened, Load::Failed(_)) {
            self.open(key.clone(), cx);
        }
        cx.emit(MainViewEvent::Picked(key));
        self.show_selected(which, cx);
        cx.notify();
    }

    /// A failure shows in the main view, and Projects reports it.
    fn open(&mut self, key: FileKey, cx: &mut Context<Self>) {
        // A file that's open already shows at once. What opened it may not have had it analyzed.
        if let Some(document) = self.worktree.state.read(cx).document(&key) {
            self.worktree.projects.update(cx, |projects, cx| {
                projects.analyze(&self.worktree.path, &document, cx)
            });
            return self.opened(key, Load::Ready(Opened::Document(document)), cx);
        }
        let worktree = self.worktree.path.clone();
        let opening = self.worktree.projects.update(cx, |projects, cx| {
            projects.open_document(worktree, key.clone(), cx)
        });
        let of = key.clone();
        let opening = cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |this, cx| this.opened(of, opened, cx)).ok();
        });
        if let Some(tab) = self.halves.file_mut(&key) {
            tab.opened = Load::Loading;
            tab.opening = Some(opening);
        }
    }

    /// Does nothing when the tab closed meanwhile, which lets the document go.
    fn opened(&mut self, key: FileKey, opened: Load<Opened>, cx: &mut Context<Self>) {
        let of = key.clone();
        let observed = opened.document().map(|document| {
            cx.observe(document, move |this, document, cx| {
                // Typing in a preview keeps it.
                if document.read(cx).is_dirty()
                    && let Some(tab) = this.halves.file_mut(&of)
                {
                    tab.preview = false;
                }
                cx.notify()
            })
        });
        let which = self.halves.which_has(&TabId::File(key.clone()));
        let tabs = &mut self.halves[which].tabs;
        let Some(tab) = tabs.file_mut(&key) else {
            return;
        };
        tab.opened = opened;
        tab.opening = None;
        tab.observed = observed;
        tab.page = None;
        if self.close_if_gone(&key, cx) {
            return;
        }
        let tabs = &mut self.halves[which].tabs;
        if tabs.selected_file().is_some_and(|tab| tab.key == key) {
            self.show_selected(which, cx);
        }
        self.follow_rendered(&key, cx);
        cx.notify();
    }

    fn pick_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab(index, cx);
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Returns the editor for a file, or else what the tab's item offers, or the view.
    fn shown_focus(&self, cx: &App) -> FocusHandle {
        let half = self.halves.used();
        match half.tabs.selected() {
            Some(Tab::File(tab)) => match &tab.page {
                Some(page) => page.focus_handle(cx),
                None => half.editor.focus_handle(cx),
            },
            Some(Tab::Item(item)) => item.focus(cx).unwrap_or(self.focus_handle.clone()),
            None => self.focus_handle.clone(),
        }
    }

    fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let which = self.halves.which_used();
        let tabs = &mut self.halves[which].tabs;
        match tabs.get(index) {
            Some(Tab::File(tab)) => {
                let key = tab.key.clone();
                self.select(key, cx)
            }
            Some(Tab::Item(_)) => {
                tabs.select(index);
                self.show_selected(which, cx);
                cx.notify();
            }
            None => {}
        }
    }

    /// Keeps the next file opened from taking the tab.
    pub(in crate::project) fn keep_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(Tab::File(tab)) = self.halves.used_mut().tabs.get_mut(index) {
            tab.preview = false;
            cx.notify();
        }
    }

    /// Closing the selected tab shows the one selected before it.
    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.halves.used().tabs.get(index).map(Tab::id) {
            self.close_tabs_by_hand(|tab, _| tab.id() == id, window, cx);
        }
    }

    /// Closes tabs in either half. A half with none left gives the other the whole main view.
    fn close_tabs(&mut self, close: impl Fn(&Tab, &App) -> bool, cx: &mut Context<Self>) {
        for which in self.halves.each() {
            self.close_tabs_in(which, &close, cx);
        }
        self.join_emptied_half();
    }

    /// Shows the tab selected before the one that showed, if that one closed.
    fn close_tabs_in(
        &mut self,
        which: Which,
        close: impl Fn(&Tab, &App) -> bool,
        cx: &mut Context<Self>,
    ) {
        let tabs = &self.halves[which].tabs;
        let shown = tabs.selected().map(Tab::id);
        let closing: Vec<usize> = (tabs.iter().enumerate())
            .filter(|(_, tab)| close(tab, cx))
            .map(|(index, _)| index)
            .collect();
        for &index in closing.iter().rev() {
            self.keep_left(which, index, cx);
            if let Tab::Item(item) = self.halves[which].tabs.close(index) {
                item.closed(cx);
            }
        }
        let tabs = &self.halves[which].tabs;
        if tabs.selected().map(Tab::id) == shown {
            return cx.notify();
        }
        match tabs.selected() {
            Some(Tab::File(_)) => self.show_picked(which, cx),
            Some(Tab::Item(_)) | None => self.show_selected(which, cx),
        }
        cx.notify();
    }

    /// Does nothing when the user closed them all or the panel isn't Changes.
    fn show_changes_if_none(&mut self, cx: &mut Context<Self>) {
        let beside_changes = self.rail.read(cx).panel() == Panel::Changes;
        let on_readme = self.unpicked == Unpicked::OnReadme;
        let shows = match self.unpicked {
            Unpicked::Nothing => self.halves.used().tabs.selected().is_none(),
            Unpicked::ClosedAll => false,
            Unpicked::OnReadme => true,
        };
        if !beside_changes || !shows {
            return;
        }
        let opened = self.open_page(&Source::Uncommitted, cx).is_some();
        if on_readme {
            if opened {
                let untouched = |tab: &Tab, _: &App| matches!(tab, Tab::File(file) if file.preview);
                self.close_tabs(untouched, cx);
            }
        } else if self.worktree.state.read(cx).changes().is_some() {
            // Changes made later mustn't take the place of the file that shows.
            self.unpicked = Unpicked::Nothing;
        }
    }

    /// Shows the item's tab if it has one, or else opens one at the end of the row.
    pub(in crate::project) fn open_tab<T: TabItem>(
        &mut self,
        item: Entity<T>,
        cx: &mut Context<Self>,
    ) {
        self.unpicked = Unpicked::Nothing;
        let id = TabId::Item(item.entity_id());
        let which = self.halves.use_half_with(&id);
        let tabs = &mut self.halves[which].tabs;
        match tabs.position(&id) {
            Some(index) => tabs.select(index),
            None => {
                let observed = cx.observe(&item, |_, _, cx| cx.notify());
                tabs.push(Tab::item(item, observed));
            }
        }
        self.show_selected(which, cx);
        cx.notify();
    }

    fn show_selected(&mut self, which: Which, cx: &mut Context<Self>) {
        self.read_if_unread(which, cx);
        let selected = self.halves[which].tabs.selected_file();
        let document = selected.and_then(|tab| tab.opened.document()).cloned();
        let key = selected.map(|tab| tab.key.clone());
        let selected = selected.and_then(|tab| self.worktree.file(&tab.key, cx));
        let conflicted = selected.is_some_and(|file| file.is_conflicted());
        if conflicted && let Some(key) = key {
            self.show_rendered(&key, false, cx);
        }
        let places = self.worktree.side_places(cx);
        let place = self.trade_places(which, document.as_ref(), cx);
        self.halves[which].editor.update(cx, |editor, cx| {
            editor.set_side_places(places, cx);
            editor.set_document_at(document, place, cx);
            editor.set_conflicted(conflicted, cx);
        });
    }

    /// Keeps where the editor is in the file it shows in that file's tab, for showing `document`
    /// in its place, and takes where the editor was in `document` from its tab.
    fn trade_places(
        &mut self,
        which: Which,
        document: Option<&Entity<Document>>,
        cx: &App,
    ) -> Option<Place> {
        if self.halves[which].editor.read(cx).document() == document {
            return None;
        }
        self.keep_place(which, cx);
        let tab = (self.halves[which].tabs).file_mut(document?.read(cx).key())?;
        tab.place.take().map(|place| *place)
    }

    fn keep_place(&mut self, which: Which, cx: &App) {
        let half = &mut self.halves[which];
        let editor = half.editor.read(cx);
        if let Some(shown) = editor.document()
            && let Some(tab) = half.tabs.file_mut(shown.read(cx).key())
        {
            tab.place = Some(Box::new(editor.place()));
        }
    }

    /// Keeps a tab with unsaved edits. A file that never had changes, opened from the Files panel,
    /// stays.
    pub(super) fn close_gone_files(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        self.close_saved(
            |tab| tab.changed && changes.uncommitted_file(&tab.key).is_none(),
            cx,
        );
    }

    /// Closes the file at `path`, or the files in the folder there. Keeps a tab with unsaved edits.
    pub(super) fn close_files_in(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.close_saved(|tab| tab.key.path.starts_with(path), cx);
    }

    fn close_saved(&mut self, closes: impl Fn(&FileTab) -> bool, cx: &mut Context<Self>) {
        self.close_tabs(
            |tab, cx| match tab {
                Tab::File(tab) => {
                    tab.key.source == Source::Uncommitted && closes(tab) && !tab.unsaved(cx)
                }
                Tab::Item(_) => false,
            },
            cx,
        );
        self.show_changes_if_none(cx);
    }

    /// `line` counts from zero.
    pub(super) fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.show_text(cx);
        let editor = self.editor().clone();
        editor.update(cx, |editor, cx| editor.go_to_line(line, window, cx));
        window.focus(&editor.focus_handle(cx), cx);
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus_page(window, cx);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.render_main_view(cx))
            .children(self.unsaved_close_dialog(window, cx))
    }
}
