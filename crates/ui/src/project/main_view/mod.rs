//! The main view beside the panel: its tabs, the editor that shows them, and its halves once it's
//! split. The project view holds it, calls it to show files, and follows what's picked and shown
//! in it through [`MainViewEvent`].

pub(super) mod close_unsaved;
mod conflicts;
pub(super) mod deleted_side;
mod half;
mod half_view;
mod run_logs;
pub(super) mod split;
mod tab_drag;
mod tab_menu;
pub(super) mod tabs;
mod terminals;

use std::path::Path;

use components::ConfirmState;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Window, div,
    prelude::*,
};
use model::{Document, FileKey, Load, Opened, Source};

use self::{
    close_unsaved::UnsavedClose,
    half::Half,
    split::Split,
    tab_drag::TabDrag,
    tab_menu::TabMenu,
    tabs::{FileTab, Tab, TabId, TabItem},
};
use super::{
    TrustWanted,
    shown_worktree::ShownWorktree,
    tab_options::{TABS, TabsMode},
};
use crate::{
    editor::{ConflictsPassed, Editor, Mode, OpenDefinition, Place},
    popover::Popover,
};

/// What happened in the main view that the view it's in follows.
pub(crate) enum MainViewEvent {
    /// A file was picked to show: in a panel, by its tab, at a definition, or a step between
    /// conflicts.
    Picked(FileKey),
    /// The file the half used last shows, or the symbol picked in it, changed.
    SelectionChanged {
        file: Option<FileKey>,
        symbol: Option<usize>,
    },
    /// How files show was picked for the panel beside the main view, which keeps it.
    ModePicked(Mode),
}

pub(crate) struct MainView {
    worktree: ShownWorktree,
    /// The view's focus, which takes the keyboard when the shown tab offers nothing, and which
    /// menus hand back.
    focus_handle: FocusHandle,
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
    /// Whether the Changes panel shows beside it, which shows the first change once no tab is
    /// left.
    changes_shown: bool,
    /// How files show, as the panel beside the main view picked.
    mode: Mode,
    /// The file and symbol last reported as selected.
    reported: (Option<FileKey>, Option<usize>),
    _subscriptions: [Subscription; 5],
}

impl EventEmitter<MainViewEvent> for MainView {}

impl EventEmitter<TrustWanted> for MainView {}

impl Focusable for MainView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MainView {
    /// The main view on `worktree`, with no tabs open.
    pub(super) fn new(
        worktree: ShownWorktree,
        focus_handle: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let half = Half::new(worktree.scope(), window, cx);
        let _subscriptions = [
            cx.observe(&worktree.state, |this, _, cx| this.follow_worktree(cx)),
            cx.observe(&worktree.projects, |this, _, cx| this.follow_worktree(cx)),
            cx.observe_self(Self::report_selection),
            Self::join_when_tabs_off(cx),
            Self::refocus_after_join(window, cx),
        ];
        Self {
            worktree,
            focus_handle,
            half,
            split: None,
            joined: false,
            tab_drag: TabDrag::default(),
            tab_menu: Popover::default(),
            unsaved_close: Popover::default(),
            emptied: false,
            changes_shown: false,
            mode: Mode::Plain,
            reported: (None, None),
            _subscriptions,
        }
    }

    /// Follows what's read of the worktree and its project. Changes read after the view opened
    /// select their first file while the Changes panel shows, as if they'd been there from the
    /// start.
    fn follow_worktree(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        self.in_each_half(|this| {
            for tab in this.half.tabs.files_mut() {
                tab.changed |= changes.find(&tab.key).is_some();
            }
            this.show_selected(cx);
        });
        self.show_first_if_none(cx);
        cx.notify()
    }

    /// Reports the file and symbol the half used last shows, whenever they're not what was last
    /// reported.
    fn report_selection(&mut self, cx: &mut Context<Self>) {
        let shown = (self.selected().cloned(), self.half.selected_symbol);
        if shown != self.reported {
            self.reported = shown.clone();
            let (file, symbol) = shown;
            cx.emit(MainViewEvent::SelectionChanged { file, symbol });
        }
    }

    /// Follows the panel shown beside the main view: files show the way it picked, and the
    /// Changes panel shows its first change once no tab is left.
    pub(super) fn follow_panel(&mut self, changes_shown: bool, mode: Mode, cx: &mut Context<Self>) {
        self.changes_shown = changes_shown;
        self.mode = mode;
        self.show_mode(cx);
        self.show_first_if_none(cx);
        cx.notify();
    }

    /// Picks how files show, as the mode switcher does, for the panel beside the main view.
    fn pick_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.show_mode(cx);
        cx.emit(MainViewEvent::ModePicked(mode));
    }

    /// Shows files in both halves the way the panel beside the main view picked.
    fn show_mode(&mut self, cx: &mut Context<Self>) {
        let mode = self.mode;
        self.in_each_half(|this| {
            this.half.editor.update(cx, |editor, cx| {
                if editor.mode() != mode {
                    editor.set_mode(mode, cx)
                }
            })
        });
    }

    /// Lets the first change show again after the user closed every tab, as picking the Changes
    /// panel on the rail does.
    pub(super) fn stop_being_emptied(&mut self) {
        self.emptied = false;
    }

    /// Drops the symbol picked in the selected file, as laying the Changes panel out another
    /// way does.
    pub(super) fn forget_symbol(&mut self, cx: &mut Context<Self>) {
        self.half.selected_symbol = None;
        cx.notify();
    }

    /// Selects the first uncommitted file when no file is selected, as once a stash comes back.
    pub(super) fn select_first_unless_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected().is_none() {
            self.select_first(cx);
            self.show_selected(cx);
        }
    }

    /// Closes the tabs of the files from `commit`, which came off the branch.
    pub(super) fn close_commit_files(&mut self, commit: &Source, cx: &mut Context<Self>) {
        let undone =
            |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if &tab.key.source == commit);
        self.close_tabs(undone, cx);
        self.show_first_if_none(cx);
        cx.notify();
    }

    /// Closes the shown tab, as its x does.
    #[cfg(feature = "mocks")]
    pub(crate) fn close_shown_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.half.tabs.selected_index() {
            self.close_tab(index, window, cx);
        }
    }

    /// Redraws the main view as `editor` changes, for whether its file has unsaved edits, and answers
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

    fn select_first(&mut self, cx: &mut Context<Self>) {
        let first = self
            .worktree
            .changes(cx)
            .uncommitted
            .first()
            .map(|file| FileKey {
                source: Source::Uncommitted,
                path: file.path.clone(),
            });
        if let Some(key) = first {
            self.select(key, None, cx);
        }
    }

    /// Selects the `index`th uncommitted file, as clicking it does.
    #[cfg(feature = "mocks")]
    pub(crate) fn select_uncommitted(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.worktree.changes(cx).uncommitted.get(index) {
            let key = FileKey {
                source: Source::Uncommitted,
                path: file.path.clone(),
            };
            self.select(key, None, cx);
        }
    }

    /// Focuses the editor and types `text` at the start of the selected file once it's open.
    #[cfg(feature = "mocks")]
    pub(crate) fn type_when_open(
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
    pub(crate) fn select_symbol(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.selected().cloned() {
            self.select(key, Some(index), cx);
        }
    }

    /// The selected file, unless what's selected is a tab of another kind or nothing.
    pub(super) fn selected(&self) -> Option<&FileKey> {
        self.half.tabs.selected_file().map(|tab| &tab.key)
    }

    /// The selected file's path, unless it's a commit's.
    pub(crate) fn selected_uncommitted(&self) -> Option<&Path> {
        self.selected()
            .filter(|key| key.source == Source::Uncommitted)
            .map(|key| key.path.as_path())
    }

    /// Shows the file `key` names, in its tab if it has one, or in a new tab at the end of the
    /// half used last.
    pub(super) fn select(&mut self, key: FileKey, symbol: Option<usize>, cx: &mut Context<Self>) {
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
                let mode = TABS.get_in(self.worktree.scope(), cx);
                let changed = self.worktree.changes(cx).find(&key).is_some();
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
        cx.emit(MainViewEvent::Picked(key.clone()));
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

    /// Shows the tab at `index` and focuses what it shows, as clicking it does.
    fn pick_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab(index, cx);
        window.focus(&self.shown_focus(cx), cx);
    }

    /// What takes the keyboard for the tab this half shows: the editor for a file, or else what
    /// the tab's item offers, or the view.
    fn shown_focus(&self, cx: &App) -> FocusHandle {
        match self.half.tabs.selected() {
            Some(Tab::File(_)) => self.half.editor.focus_handle(cx),
            Some(Tab::Item(item)) => item.focus(cx).unwrap_or(self.focus_handle.clone()),
            None => self.focus_handle.clone(),
        }
    }

    /// Shows the tab at `index`.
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
    pub(in crate::project) fn keep_tab(&mut self, index: usize, cx: &mut Context<Self>) {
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
        if self.changes_shown && self.half.tabs.selected().is_none() && !self.emptied {
            self.select_first(cx);
        }
    }

    /// Opens `item` in a tab of its own at the end of the row and shows it, or shows its tab if
    /// it has one.
    pub(in crate::project) fn open_tab<T: TabItem>(
        &mut self,
        item: Entity<T>,
        cx: &mut Context<Self>,
    ) {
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
        let selected = self.selected().and_then(|key| self.worktree.file(key, cx));
        let conflicted = selected.is_some_and(|file| file.is_conflicted());
        let arrived = document.is_some()
            && self.half.entering_conflicts.as_ref().map(|(key, _)| key) == self.selected();
        let entering = arrived
            .then(|| self.half.entering_conflicts.take())
            .flatten();
        let shown = document.is_some();
        let branch = self.worktree.branch(cx);
        let in_progress = self.worktree.changes(cx).in_progress.clone();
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

    /// Closes the tabs of uncommitted files whose changes are gone, such as by a commit, unless
    /// they have unsaved edits. A file that never had changes, opened from the Files panel,
    /// stays.
    pub(super) fn close_gone_files(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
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

    /// Shows `next`, the file picked to follow the discarded ones, then closes the discarded one
    /// that showed. The outer none is for a selection the discard left alone.
    pub(super) fn show_after_discard(
        &mut self,
        next: Option<Option<FileKey>>,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = next else {
            return;
        };
        let discarded = self.selected().cloned();
        // The next file shows first, so closing the discarded one doesn't go back to another.
        if let Some(key) = next.filter(|key| self.worktree.changes(cx).find(key).is_some()) {
            self.select(key, None, cx);
        }
        let shown = |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if Some(&tab.key) == discarded.as_ref());
        self.close_tabs(shown, cx);
        self.show_first_if_none(cx);
    }

    /// Puts the cursor on `line` of the editor's file, counted from zero, and focuses the editor,
    /// as the palette's `line:` does.
    pub(super) fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.half
            .editor
            .update(cx, |editor, cx| editor.go_to_line(line, window, cx));
        window.focus(&self.half.editor.focus_handle(cx), cx);
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.render_main_view(cx))
            .children(self.unsaved_close_dialog(window, cx))
    }
}
