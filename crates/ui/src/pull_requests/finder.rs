//! What the panel and the page share: the list of open pull requests, the filters and which one
//! shows. A filter keeps the changes made to it until they're saved or undone. The person's own are
//! saved for the project, so its other windows and worktrees show them too.

use std::{collections::HashSet, mem, path::PathBuf, time::Duration};

use components::IconName;
use gpui::{App, Context, Entity, SharedString, Subscription, Task};
use model::{
    Notice, Notices, Origin, ProjectId, PullRequestList, PullRequestSummary, PullRequests, Severity,
};
use settings::Settings;

use super::{
    filter::{Filter, Reviewed, Size, State, Value},
    look::{ALL_OPEN, BLUE, COLORS, CYAN, FOR_YOU, Look, ORANGE},
    saved::{SavedFilter, SavedFilters},
};

/// How long after the last key a name is saved.
const NAME_SETTLES: Duration = Duration::from_millis(400);

/// Whose filter one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Own,
    Suggested,
    /// Being made, and not in the panel yet.
    New,
}

/// What the page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    All,
    ForYou,
    /// The filter with this id.
    Filter(usize),
}

pub struct Entry {
    pub id: usize,
    pub kind: Kind,
    pub name: SharedString,
    /// The icon picked for it. Until one is, it follows what it filters by.
    icon: Option<IconName>,
    color: usize,
    saved: Filter,
    shown: Filter,
}

impl Entry {
    pub fn look(&self) -> Look {
        Look::new(self.icon.unwrap_or_else(|| self.shown.icon()), self.color)
    }

    pub fn changed(&self) -> bool {
        !self.saved.finds_same_as(&self.shown)
    }

    /// What it filters by stands in while its name is cleared.
    fn title(&self) -> SharedString {
        match self.name.trim().is_empty() {
            true => self.saved.name(),
            false => self.name.clone(),
        }
    }

    pub fn saved(&self) -> &Filter {
        &self.saved
    }
}

pub struct Finder {
    /// Shared with the project's other worktrees.
    list: Entity<PullRequestList>,
    _following: Subscription,
    /// The files the worktree's branch changes.
    branch_files: HashSet<PathBuf>,
    /// Other people's that change one of `branch_files`, by number, with the file's name.
    nearby: Vec<(usize, SharedString)>,
    place: Place,
    /// What narrows All open, which is never saved.
    all: Filter,
    entries: Vec<Entry>,
    next: usize,
    /// Where the filters are saved, or `None` for ones nothing saves.
    project: Option<ProjectId>,
    /// As last saved or read.
    saved: SavedFilters,
    /// Saves a name that's being typed.
    naming: Option<Task<()>>,
    _saving: [Subscription; 2],
}

impl Finder {
    pub fn new(
        list: Entity<PullRequestList>,
        project: Option<ProjectId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut finder = Self {
            _following: cx.observe(&list, |finder, _, cx| finder.find_nearby(cx)),
            list,
            branch_files: HashSet::new(),
            nearby: Vec::new(),
            place: Place::All,
            all: Filter::default(),
            entries: Vec::new(),
            next: 0,
            project,
            saved: SavedFilters::default(),
            naming: None,
            _saving: [
                cx.observe_global::<Settings>(Self::follow_saved),
                cx.on_release(|finder, cx| {
                    finder.naming.take().is_some().then(|| finder.save_own(cx));
                }),
            ],
        };
        let ready = Value::State(State::Ready);
        let suggested = [
            (
                "Quick reviews",
                ORANGE,
                Filter::of([ready.clone(), Value::Size(Size::UNDER_50)]),
            ),
            (
                "Not reviewed yet",
                CYAN,
                Filter::of([ready, Value::Review(Reviewed::NotYet)]),
            ),
            (
                "New since review",
                BLUE,
                Filter::of([Value::Review(Reviewed::NewSince)]),
            ),
        ];
        for (name, color, filter) in suggested {
            finder.add(Kind::Suggested, name.into(), color, filter);
        }
        finder.follow_saved(cx);
        finder
    }

    /// Takes in what another window saved, or an edit to the file. A filter with changes that
    /// aren't saved keeps them.
    fn follow_saved(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project else { return };
        let saved = SavedFilters::of(project, cx);
        if saved == self.saved {
            return;
        }
        let entries = mem::take(&mut self.entries).into_iter();
        let (mut own, others): (Vec<_>, Vec<_>) =
            entries.partition(|entry| entry.kind == Kind::Own);
        self.entries = others;
        for kept in &saved.filters {
            let gone = |entry: &Entry| saved.filters.iter().all(|kept| kept.name != entry.name);
            // One whose name is gone was renamed.
            let known = (own.iter().position(|entry| entry.name == kept.name))
                .or_else(|| own.iter().position(gone));
            let filter = kept.filter();
            match known {
                Some(at) => self.entries.push(own.remove(at)),
                None => {
                    self.add(Kind::Own, kept.name.clone(), kept.color(), filter.clone());
                }
            }
            let entry = self.entries.last_mut().expect("it was just added");
            if !entry.changed() {
                entry.shown = filter.clone();
            }
            entry.saved = filter;
            entry.name = kept.name.clone();
            entry.icon = kept.icon();
            entry.color = kept.color();
        }
        if matches!(self.place, Place::Filter(_)) && self.entry().is_none() {
            self.place = Place::All;
        }
        self.saved = saved;
        cx.notify();
    }

    fn save_own(&mut self, cx: &mut App) {
        self.naming = None;
        let Some(project) = self.project else { return };
        let own = self.entries(Kind::Own);
        let filters = own.map(|entry| {
            SavedFilter::new(entry.name.clone(), entry.icon, entry.color, &entry.saved)
        });
        let saved = SavedFilters {
            filters: filters.collect(),
        };
        if saved.save(project, cx) {
            self.saved = saved;
        } else {
            let notice = Notice {
                severity: Severity::Error,
                origin: Origin::Config,
                title: "Couldn't save your filters".into(),
                detail: Some(
                    SharedString::from("Your settings file for this project has a mistake").into(),
                ),
            };
            Notices::post(notice, cx);
        }
    }

    fn add(&mut self, kind: Kind, name: SharedString, color: usize, filter: Filter) -> usize {
        let id = self.next;
        self.next += 1;
        self.entries.push(Entry {
            id,
            kind,
            name,
            icon: None,
            color,
            saved: filter.clone(),
            shown: filter,
        });
        id
    }

    pub fn list(&self) -> &Entity<PullRequestList> {
        &self.list
    }

    /// Finds in `list` from now on, once the project's remotes lead to another.
    pub fn set_list(&mut self, list: Entity<PullRequestList>, cx: &mut Context<Self>) {
        if self.list != list {
            self._following = cx.observe(&list, |finder, _, cx| finder.find_nearby(cx));
            self.list = list;
            self.find_nearby(cx);
        }
    }

    pub fn set_branch_files(&mut self, files: HashSet<PathBuf>, cx: &mut Context<Self>) {
        if self.branch_files != files {
            self.branch_files = files;
            self.find_nearby(cx);
        }
    }

    fn find_nearby(&mut self, cx: &mut Context<Self>) {
        let nearby = self.pulls(cx).map(|pulls| {
            let nearby = pulls.nearby(&self.branch_files).into_iter();
            let named = nearby.filter_map(|(pull, path)| {
                let file = path.file_name()?.to_string_lossy().into_owned();
                Some((pull.number, file.into()))
            });
            named.collect()
        });
        self.nearby = nearby.unwrap_or_default();
        cx.notify();
    }

    /// Other people's that change a file the worktree's branch changes too, each with the name of
    /// the first such file. The one with the most in common comes first.
    pub fn nearby<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = (&'a PullRequestSummary, &'a SharedString)> {
        let pulls = self.pulls(cx);
        let nearby = self.nearby.iter();
        nearby.filter_map(move |(number, file)| Some((pulls?.get(*number)?, file)))
    }

    /// `None` until some are read.
    pub fn pulls<'a>(&self, cx: &'a App) -> Option<&'a PullRequests> {
        self.list.read(cx).pulls()
    }

    pub fn open<'a>(&self, cx: &'a App) -> &'a [PullRequestSummary] {
        self.pulls(cx).map_or(&[], |pulls| &pulls.open)
    }

    pub fn place(&self) -> Place {
        self.place
    }

    /// In the panel's order.
    pub fn entries(&self, kind: Kind) -> impl Iterator<Item = &Entry> {
        (self.entries.iter()).filter(move |entry| entry.kind == kind)
    }

    /// `None` while All open or For you shows.
    pub fn entry(&self) -> Option<&Entry> {
        let Place::Filter(id) = self.place else {
            return None;
        };
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn title(&self, place: Place) -> (SharedString, Look) {
        match place {
            Place::All => ("All open".into(), ALL_OPEN),
            Place::ForYou => ("For you".into(), FOR_YOU),
            Place::Filter(id) => match self.entries.iter().find(|entry| entry.id == id) {
                Some(entry) => (entry.title(), entry.look()),
                None => self.title(Place::All),
            },
        }
    }

    fn entry_mut(&mut self) -> Option<&mut Entry> {
        let Place::Filter(id) = self.place else {
            return None;
        };
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    /// `None` for For you, which isn't narrowed.
    pub fn filter(&self) -> Option<&Filter> {
        match self.place {
            Place::All => Some(&self.all),
            Place::ForYou => None,
            Place::Filter(_) => self.entry().map(|entry| &entry.shown),
        }
    }

    pub fn count(&self, filter: &Filter, cx: &App) -> usize {
        self.open(cx)
            .iter()
            .filter(|pull| filter.matches(pull))
            .count()
    }

    /// Drops a filter that's being made, unless it's what shows.
    pub fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.entries
            .retain(|entry| entry.kind != Kind::New || place == Place::Filter(entry.id));
        cx.notify();
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Filter), cx: &mut Context<Self>) {
        let filter = match self.place {
            Place::All => &mut self.all,
            Place::ForYou => return,
            Place::Filter(_) => match self.entry_mut() {
                Some(entry) => &mut entry.shown,
                None => return,
            },
        };
        let before = filter.clone();
        change(filter);
        if *filter != before {
            cx.notify();
        }
    }

    /// Goes around, so neighbors differ.
    fn next_color(&self) -> usize {
        1 + self.entries(Kind::Own).count() % (COLORS.len() - 1)
    }

    /// Does nothing while one is being made already.
    pub fn start_new(&mut self, cx: &mut Context<Self>) {
        if self.entries(Kind::New).next().is_some() {
            return;
        }
        let id = self.add(
            Kind::New,
            SharedString::default(),
            self.next_color(),
            Filter::default(),
        );
        self.show(Place::Filter(id), cx);
    }

    /// Saves the changes to the filter that shows. Changes to All open or a suggested filter are
    /// saved as a new filter, and the one they were made to goes back to how it was.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let for_new = match self.entry_mut() {
            Some(entry) if entry.kind == Kind::Suggested => {
                Some(mem::replace(&mut entry.shown, entry.saved.clone()))
            }
            Some(entry) => {
                entry.saved = entry.shown.clone();
                entry.name = entry.title();
                entry.kind = Kind::Own;
                None
            }
            None => Some(mem::take(&mut self.all)),
        };
        if let Some(filter) = for_new {
            let id = self.add(Kind::Own, filter.name(), self.next_color(), filter);
            self.place = Place::Filter(id);
        }
        self.save_own(cx);
        cx.notify();
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.shown = entry.saved.clone();
            cx.notify();
        }
    }

    /// Shows All open in its place.
    pub fn remove(&mut self, cx: &mut Context<Self>) {
        let place = self.place;
        self.entries
            .retain(|entry| place != Place::Filter(entry.id));
        self.save_own(cx);
        self.show(Place::All, cx);
    }

    pub fn rename(&mut self, name: SharedString, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut().filter(|entry| entry.name != name) {
            entry.name = name;
            self.naming = Some(cx.spawn(async move |finder, cx| {
                cx.background_executor().timer(NAME_SETTLES).await;
                finder.update(cx, |finder, cx| finder.save_own(cx)).ok();
            }));
            cx.notify();
        }
    }

    pub fn set_icon(&mut self, icon: IconName, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.icon = Some(icon);
            self.save_own(cx);
            cx.notify();
        }
    }

    pub fn set_color(&mut self, color: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.color = color;
            self.save_own(cx);
            cx.notify();
        }
    }
}

#[cfg(feature = "mocks")]
mod mocks;

#[cfg(test)]
mod tests;
