//! The main view's open tabs: what each one holds, which is selected, and which to go back to
//! when it closes.

use components::IconName;
use gpui::{
    AnyView, App, Context, Entity, EntityId, FocusHandle, ListOffset, Render, SharedString,
    Subscription, Task,
};
use model::{FileKey, Load, Opened};

use super::markdown_page::MarkdownPage;
use crate::editor::Place;

/// Something besides a file that a tab can hold, such as a terminal or the log viewer. Open one
/// with `MainView::open_tab`.
pub(crate) trait TabItem: Render {
    fn label(&self, cx: &App) -> SharedString;

    /// The short sha after its label, for something from one commit.
    fn sha(&self, _cx: &App) -> Option<SharedString> {
        None
    }

    fn icon(&self) -> IconName;

    /// Whether closing it would lose work, such as a terminal still running a command.
    fn unsaved(&self, _cx: &App) -> bool {
        false
    }

    /// Called once the user closes its tab, such as to end a terminal's shell.
    fn closed(&mut self, _cx: &mut Context<Self>) {}

    /// What takes the keyboard when its tab shows, if anything in it does.
    fn focus(&self, _cx: &App) -> Option<FocusHandle> {
        None
    }
}

trait ItemHandle {
    fn id(&self) -> EntityId;
    fn label(&self, cx: &App) -> SharedString;
    fn sha(&self, cx: &App) -> Option<SharedString>;
    fn icon(&self, cx: &App) -> IconName;
    fn unsaved(&self, cx: &App) -> bool;
    fn closed(&self, cx: &mut App);
    fn focus(&self, cx: &App) -> Option<FocusHandle>;
    fn view(&self) -> AnyView;
}

impl<T: TabItem> ItemHandle for Entity<T> {
    fn id(&self) -> EntityId {
        self.entity_id()
    }

    fn label(&self, cx: &App) -> SharedString {
        self.read(cx).label(cx)
    }

    fn sha(&self, cx: &App) -> Option<SharedString> {
        self.read(cx).sha(cx)
    }

    fn icon(&self, cx: &App) -> IconName {
        self.read(cx).icon()
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.read(cx).unsaved(cx)
    }

    fn closed(&self, cx: &mut App) {
        self.update(cx, |item, cx| item.closed(cx));
    }

    fn focus(&self, cx: &App) -> Option<FocusHandle> {
        self.read(cx).focus(cx)
    }

    fn view(&self) -> AnyView {
        self.clone().into()
    }
}

pub(in crate::project) enum Tab {
    File(FileTab),
    Item(ItemTab),
}

/// A file's tab. Holding what the file opened to keeps its document open until the tab closes.
pub(in crate::project) struct FileTab {
    pub key: FileKey,
    pub opened: Load<Opened>,
    pub opening: Option<Task<()>>,
    /// Redraws the view when the document's text or saved state changes, for its unsaved dot.
    pub observed: Option<Subscription>,
    /// Whether the file had changes while the tab was open, so the tab closes once they're
    /// committed.
    pub changed: bool,
    /// Whether the next file opened takes the tab, until it's typed in or its tab is double-clicked.
    /// True under the Preview setting, and for a README that opened by itself.
    pub preview: bool,
    /// Where the editor was in the file when another tab showed, to show it there again.
    pub place: Option<Box<Place>>,
    /// Whether the tab is from when the worktree last showed, so its file may be gone.
    pub reopened: bool,
    /// Whether a Markdown file shows as a page rather than as text.
    pub rendered: bool,
    /// That page, once the file is open.
    pub page: Option<Entity<MarkdownPage>>,
    /// What the page opens scrolled to, if not its start.
    pub page_top: Option<Box<ListOffset>>,
}

pub(in crate::project) struct ItemTab {
    item: Box<dyn ItemHandle>,
    /// Redraws the view when the item changes, such as its label.
    _observed: Subscription,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::project) enum TabId {
    File(FileKey),
    Item(EntityId),
}

impl Tab {
    pub fn id(&self) -> TabId {
        match self {
            Tab::File(file) => TabId::File(file.key.clone()),
            Tab::Item(item) => TabId::Item(item.item.id()),
        }
    }

    pub fn item_view<T: TabItem>(&self) -> Option<Entity<T>> {
        match self {
            Tab::Item(item) => item.view().downcast().ok(),
            Tab::File(_) => None,
        }
    }

    pub fn item<T: TabItem>(item: Entity<T>, observed: Subscription) -> Self {
        Tab::Item(ItemTab {
            item: Box::new(item),
            _observed: observed,
        })
    }
}

impl FileTab {
    pub fn new(key: FileKey, changed: bool, preview: bool) -> Self {
        Self {
            key,
            opened: Load::Loading,
            opening: None,
            observed: None,
            changed,
            preview,
            place: None,
            reopened: false,
            rendered: false,
            page: None,
            page_top: None,
        }
    }

    /// Whether nothing has asked for the file yet, as in a reopened tab that hasn't shown.
    pub fn unread(&self) -> bool {
        matches!(self.opened, Load::Loading) && self.opening.is_none()
    }

    pub fn unsaved(&self, cx: &App) -> bool {
        self.opened
            .document()
            .is_some_and(|document| document.read(cx).is_dirty())
    }
}

impl ItemTab {
    pub fn label(&self, cx: &App) -> SharedString {
        self.item.label(cx)
    }

    pub fn sha(&self, cx: &App) -> Option<SharedString> {
        self.item.sha(cx)
    }

    pub fn icon(&self, cx: &App) -> IconName {
        self.item.icon(cx)
    }

    pub fn unsaved(&self, cx: &App) -> bool {
        self.item.unsaved(cx)
    }

    pub fn closed(&self, cx: &mut App) {
        self.item.closed(cx)
    }

    pub fn focus(&self, cx: &App) -> Option<FocusHandle> {
        self.item.focus(cx)
    }

    pub fn view(&self) -> AnyView {
        self.item.view()
    }
}

#[derive(Default)]
pub(in crate::project) struct Tabs {
    open: Vec<Tab>,
    selected: Option<usize>,
    /// Every open tab, the one selected longest ago first.
    recent: Vec<TabId>,
}

impl Tabs {
    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.open.iter()
    }

    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn get(&self, index: usize) -> Option<&Tab> {
        self.open.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Tab> {
        self.open.get_mut(index)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected(&self) -> Option<&Tab> {
        self.open.get(self.selected?)
    }

    pub fn selected_file(&self) -> Option<&FileTab> {
        match self.selected()? {
            Tab::File(file) => Some(file),
            Tab::Item(_) => None,
        }
    }

    /// The one selected last comes first.
    pub fn recent(&self) -> impl Iterator<Item = &TabId> {
        self.recent.iter().rev()
    }

    pub fn position(&self, id: &TabId) -> Option<usize> {
        self.open.iter().position(|tab| tab.id() == *id)
    }

    pub fn files_mut(&mut self) -> impl Iterator<Item = &mut FileTab> {
        self.open.iter_mut().filter_map(|tab| match tab {
            Tab::File(file) => Some(file),
            Tab::Item(_) => None,
        })
    }

    pub fn preview(&self) -> Option<usize> {
        self.open
            .iter()
            .position(|tab| matches!(tab, Tab::File(file) if file.preview))
    }

    pub fn file_mut(&mut self, key: &FileKey) -> Option<&mut FileTab> {
        self.files_mut().find(|file| file.key == *key)
    }

    pub fn select(&mut self, index: usize) {
        let id = self.open[index].id();
        self.recent.retain(|each| *each != id);
        self.recent.push(id);
        self.selected = Some(index);
    }

    pub fn push(&mut self, tab: Tab) -> usize {
        self.insert(self.open.len(), tab)
    }

    /// Puts it at the end if `index` is past it.
    pub fn insert(&mut self, index: usize, tab: Tab) -> usize {
        let index = index.min(self.open.len());
        self.open.insert(index, tab);
        self.select(index);
        index
    }

    /// Returns where the tab went, which is the end of the row when `to` is past it.
    pub fn move_to(&mut self, from: usize, to: usize) -> usize {
        let selected = self.selected().map(Tab::id);
        let tab = self.open.remove(from);
        let to = to.min(self.open.len());
        self.open.insert(to, tab);
        self.selected = selected.and_then(|id| self.position(&id));
        to
    }

    /// Counts the added tabs as selected before any of these, and keeps the selection.
    pub fn append(&mut self, other: Tabs) {
        self.open.extend(other.open);
        self.recent.splice(0..0, other.recent);
    }

    pub fn replace(&mut self, index: usize, tab: Tab) {
        let old = std::mem::replace(&mut self.open[index], tab).id();
        self.recent.retain(|each| *each != old);
        self.select(index);
    }

    /// Closing the selected tab selects the one selected before it.
    pub fn close(&mut self, index: usize) -> Tab {
        let tab = self.open.remove(index);
        let id = tab.id();
        self.recent.retain(|each| *each != id);
        self.selected = match self.selected {
            Some(selected) if selected == index => self
                .recent
                .last()
                .and_then(|previous| self.position(previous)),
            Some(selected) if selected > index => Some(selected - 1),
            selected => selected,
        };
        tab
    }
}

#[cfg(test)]
mod tests;
