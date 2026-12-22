//! What the panel and the page share: the open pull requests, the filters a person has, and which
//! one shows. A filter keeps the changes made to it until they're saved or undone.

use std::time::SystemTime;

use components::IconName;
use gpui::{Context, SharedString};
use model::{PullRequest, PullRequests};

use super::{
    filter::{Filter, Reviewed, Size, State, Value},
    look::{ALL_OPEN, BLUE, COLORS, CYAN, FOR_YOU, Look, ORANGE},
};

/// Fewer than this fit on a screen, where suggesting filters is no help.
const WORTH_SUGGESTING: usize = 10;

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

    /// Its name, or what it filters by while its name is cleared.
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
    /// `None` until they're read the first time.
    pulls: Option<PullRequests>,
    /// When `pulls` was read, while GitHub can't be reached to read them again.
    stale: Option<SystemTime>,
    place: Place,
    /// What narrows All open, which is never saved.
    all: Filter,
    entries: Vec<Entry>,
    /// The id the next filter gets.
    next: usize,
}

impl Finder {
    pub fn new(pulls: Option<PullRequests>) -> Self {
        let mut finder = Self {
            pulls,
            stale: None,
            place: Place::All,
            all: Filter::default(),
            entries: Vec::new(),
            next: 0,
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
        finder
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

    pub fn pulls(&self) -> Option<&PullRequests> {
        self.pulls.as_ref()
    }

    pub fn open(&self) -> &[PullRequest] {
        self.pulls.as_ref().map_or(&[], |pulls| &pulls.open)
    }

    pub fn stale(&self) -> Option<SystemTime> {
        self.stale
    }

    pub fn place(&self) -> Place {
        self.place
    }

    /// The filters of `kind`, in the panel's order.
    pub fn entries(&self, kind: Kind) -> impl Iterator<Item = &Entry> {
        let few = kind == Kind::Suggested
            && (self.pulls.as_ref()).is_some_and(|pulls| pulls.open.len() < WORTH_SUGGESTING);
        (self.entries.iter()).filter(move |entry| entry.kind == kind && !few)
    }

    /// The filter that shows, unless All open or For you does.
    pub fn entry(&self) -> Option<&Entry> {
        let Place::Filter(id) = self.place else {
            return None;
        };
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// What `place` is called, and how it looks.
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

    /// What narrows the list that shows. For you isn't narrowed.
    pub fn filter(&self) -> Option<&Filter> {
        match self.place {
            Place::All => Some(&self.all),
            Place::ForYou => None,
            Place::Filter(_) => self.entry().map(|entry| &entry.shown),
        }
    }

    pub fn count(&self, filter: &Filter) -> usize {
        self.open()
            .iter()
            .filter(|pull| filter.matches(pull))
            .count()
    }

    /// Shows `place`. A filter being made is dropped, unless it's what shows.
    pub fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.entries
            .retain(|entry| entry.kind != Kind::New || place == Place::Filter(entry.id));
        cx.notify();
    }

    /// Changes what narrows the list that shows.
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

    /// The color for the next filter a person makes, going around so neighbors differ.
    fn next_color(&self) -> usize {
        1 + self.entries(Kind::Own).count() % (COLORS.len() - 1)
    }

    /// Starts a filter with nothing in it, unless one is being made already.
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

    /// Keeps what shows as one of the person's own filters, with the changes made to it. From
    /// All open that's a new filter, which leaves All open whole again.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.place == Place::All {
            let filter = std::mem::take(&mut self.all);
            let id = self.add(Kind::Own, filter.name(), self.next_color(), filter);
            self.place = Place::Filter(id);
        } else if let Some(entry) = self.entry_mut() {
            entry.kind = Kind::Own;
            entry.saved = entry.shown.clone();
            entry.name = entry.title();
        }
        cx.notify();
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.shown = entry.saved.clone();
            cx.notify();
        }
    }

    /// Takes the filter that shows out of the panel, and shows All open.
    pub fn remove(&mut self, cx: &mut Context<Self>) {
        let place = self.place;
        self.entries
            .retain(|entry| place != Place::Filter(entry.id));
        self.show(Place::All, cx);
    }

    pub fn rename(&mut self, name: SharedString, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut().filter(|entry| entry.name != name) {
            entry.name = name;
            cx.notify();
        }
    }

    pub fn set_icon(&mut self, icon: IconName, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.icon = Some(icon);
            cx.notify();
        }
    }

    pub fn set_color(&mut self, color: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry_mut() {
            entry.color = color;
            cx.notify();
        }
    }
}

#[cfg(feature = "mocks")]
impl Finder {
    /// Adds a filter as if the person had saved it.
    pub fn keep(&mut self, name: &'static str, look: Look, filter: Filter) -> Place {
        let id = self.add(Kind::Own, name.into(), look.color, filter);
        self.entries.last_mut().expect("it was just added").icon = Some(look.icon);
        Place::Filter(id)
    }

    /// Says GitHub can't be reached since the list was read at `read`.
    pub fn lose_connection(&mut self, read: SystemTime) {
        self.stale = Some(read);
    }
}

#[cfg(test)]
mod tests;
