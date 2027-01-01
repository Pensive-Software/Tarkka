//! A repository's open pull requests as they're read from its forge, a part at a time, and kept
//! until Tarkka quits.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Error, Result};
use gpui::{App, AppContext, AsyncApp, Context, Entity, Global, SharedString, Task, WeakEntity};

use crate::{
    Backend, Failure, ForgeBackend, ForgeProblem, ForgeRepository, ForgeSignIn, LivePullRequest,
    MergeMethod, NextPart, Origin, ProjectId, Projects, PullRequestPart, PullRequestSummary,
    PullRequests, ReadError, clock,
    live_pull_request::{MergedWith, StateChanged},
};

/// How long a list goes for each part it took to read, before it's old enough to read again
/// unasked. GitHub allows 5,000 points an hour and a part takes up to 6, so one repository uses at
/// most 720 of them this way, however many pull requests it has.
const FRESH_PER_PART: Duration = Duration::from_secs(30);
/// How long the shortest list goes.
const FRESH_AT_LEAST: Duration = Duration::from_secs(60);

/// Every repository's list, once something asks for it.
#[derive(Default)]
pub struct PullRequestLists {
    /// None where there's no forge to read.
    backend: Option<Backend<dyn ForgeBackend>>,
    /// By the repository's remotes, which its worktrees have in common.
    lists: HashMap<Vec<String>, Entity<PullRequestList>>,
    /// How the person merged last in each repository.
    methods: HashMap<ForgeRepository, MergeMethod>,
    /// Each pull request that was opened, which has comments that may not be saved yet.
    opened: Vec<Entity<LivePullRequest>>,
}

struct GlobalLists(Entity<PullRequestLists>);

impl Global for GlobalLists {}

impl PullRequestLists {
    pub fn new(backend: Option<Arc<dyn ForgeBackend>>) -> Self {
        Self {
            backend: backend.map(|backend| Backend::new(backend, Origin::Forge)),
            lists: HashMap::new(),
            methods: HashMap::new(),
            opened: Vec::new(),
        }
    }

    /// The app's lists, made with no forge on first use.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(lists) = cx.try_global::<GlobalLists>() {
            return lists.0.clone();
        }
        let lists = cx.new(|_| Self::default());
        Self::set_global(lists.clone(), cx);
        lists
    }

    pub fn set_global(lists: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalLists(lists));
    }

    /// The list of the repository with `remotes`, each as [`crate::remote_key`] writes it, or
    /// `None` with no forge to read. Nothing is read until the list is told to.
    pub fn of(&mut self, remotes: &[String], cx: &mut App) -> Option<Entity<PullRequestList>> {
        let backend = self.backend.as_ref()?;
        let list = self.lists.entry(remotes.to_vec()).or_insert_with(|| {
            let (backend, remotes) = (backend.clone(), remotes.to_vec());
            cx.new(|_| PullRequestList::new(backend, remotes))
        });
        Some(list.clone())
    }

    /// The list of the project's repository, as [`Self::of`] gives it.
    pub fn of_project(
        project: ProjectId,
        projects: &Entity<Projects>,
        cx: &mut App,
    ) -> Option<Entity<PullRequestList>> {
        let project = projects.read(cx).project(project)?;
        let remotes = project.repository.identity.remotes.clone();
        Self::global(cx).update(cx, |lists, cx| lists.of(&remotes, cx))
    }

    /// The same one every time for a pull request, or `None` with no forge to read.
    pub fn open(
        &mut self,
        repository: ForgeRepository,
        pull: PullRequestSummary,
        cx: &mut Context<Self>,
    ) -> Option<Entity<LivePullRequest>> {
        let mut opened = self.opened.iter();
        if let Some(open) = opened.find(|it| it.read(cx).is(&repository, pull.number)) {
            return Some(open.clone());
        }
        let backend = self.backend.clone()?;
        let open = cx.new(|_| LivePullRequest::new(backend, repository, pull));
        cx.subscribe(&open, |lists, changed, _: &StateChanged, cx| {
            lists.follow_change(&changed, cx)
        })
        .detach();
        cx.subscribe(&open, |lists, merged, MergedWith(method), cx| {
            let repository = merged.read(cx).repository().clone();
            lists.methods.insert(repository, *method);
        })
        .detach();
        self.opened.push(open.clone());
        Some(open)
    }

    /// Has the rest of the repository catch up with a change to one: its list, and the ones that may
    /// have it in their stack.
    fn follow_change(&self, changed: &Entity<LivePullRequest>, cx: &mut Context<Self>) {
        let repository = changed.read(cx).repository().clone();
        for list in self.lists.values() {
            if list.read(cx).repository() == Some(&repository) {
                list.update(cx, |list, cx| list.start_over(clock::now(), cx));
            }
        }
        for other in self.opened.iter().filter(|other| *other != changed) {
            if *other.read(cx).repository() == repository {
                other.update(cx, |other, _| other.fell_behind());
            }
        }
    }

    /// How the person merged last in `repository`, since Tarkka started.
    pub fn last_method(repository: &ForgeRepository, cx: &App) -> Option<MergeMethod> {
        let lists = cx.try_global::<GlobalLists>()?.0.read(cx);
        lists.methods.get(repository).copied()
    }

    /// Reads the picture of the person or team called `name`, as the bytes of an image file. Returns
    /// `None` when the forge has no picture of them. The task gives `None` when reading the picture
    /// failed.
    pub fn picture(name: &str, cx: &App) -> Option<Task<Option<Vec<u8>>>> {
        let lists = cx.try_global::<GlobalLists>()?.0.read(cx);
        let backend = lists.backend.as_ref()?;
        let name = name.to_owned();
        let has_one = backend.known(|forge| forge.has_picture(&name));
        has_one.then(|| backend.try_call(move |forge| forge.picture(&name), cx))
    }

    /// Reads an image as [`ForgeBackend::image`] does. Returns `None` with no forge to read. The task
    /// gives `None` when reading the image failed.
    pub fn image(
        repository: &ForgeRepository,
        source: &str,
        cx: &App,
    ) -> Option<Task<Option<Vec<u8>>>> {
        let lists = cx.try_global::<GlobalLists>()?.0.read(cx);
        let backend = lists.backend.as_ref()?;
        let (repository, source) = (repository.clone(), source.to_owned());
        Some(backend.try_call(move |forge| forge.image(&repository, &source), cx))
    }

    /// Every pull request that was opened since Tarkka started.
    pub fn opened(cx: &App) -> &[Entity<LivePullRequest>] {
        let lists = cx.try_global::<GlobalLists>();
        lists.map_or(&[], |lists| &lists.0.read(cx).opened)
    }
}

/// Why a list couldn't be read, or only in part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// No forge Tarkka knows has the repository.
    NotOnForge,
    Problem(ForgeProblem),
    Failed(ReadError),
}

impl From<Error> for Unread {
    fn from(error: Error) -> Self {
        match error.downcast() {
            Ok(problem) => Self::Problem(problem),
            Err(error) => Self::Failed((&error).into()),
        }
    }
}

/// One repository's open pull requests. It's read in rounds, each of which goes over every part.
/// What was read before stays until a round ends, and one that's stopped goes on where it was.
pub struct PullRequestList {
    backend: Backend<dyn ForgeBackend>,
    remotes: Vec<String>,
    repository: Option<ForgeRepository>,
    /// `None` until the first part is read.
    pulls: Option<PullRequests>,
    total: usize,
    /// The last round to end.
    ended: Option<Ended>,
    /// The round that's running, or that stopped partway.
    round: Option<Round>,
    reading: Option<Task<()>>,
    unread: Option<Unread>,
    /// By the full SHA of each commit that [`Self::came_with`] found one for.
    came_with: HashMap<SharedString, PullRequestSummary>,
}

struct Ended {
    started: SystemTime,
    parts: usize,
}

struct Round {
    started: SystemTime,
    /// The numbers of the ones read so far.
    read: HashSet<usize>,
    parts: usize,
    next: Option<NextPart>,
    /// When the newest one in the first part was updated. One updated later has moved up from a
    /// part that wasn't read yet.
    newest: Option<SystemTime>,
    /// Whether every part was read, and now those that moved up are.
    catching_up: bool,
}

impl Round {
    fn new(started: SystemTime) -> Self {
        Self {
            started,
            read: HashSet::new(),
            parts: 0,
            next: None,
            newest: None,
            catching_up: false,
        }
    }

    /// Notes that `part` was read, and returns whether it was the last.
    fn note(&mut self, part: &PullRequestPart) -> bool {
        if self.parts == 0 {
            self.newest = part.pulls.first().map(|pull| pull.updated);
        }
        self.parts += 1;
        self.read.extend(part.pulls.iter().map(|pull| pull.number));
        self.next = part.next.clone();
        if self.catching_up {
            let oldest = part.pulls.last().map(|pull| pull.updated);
            return self.next.is_none() || oldest <= self.newest;
        }
        self.catching_up = self.next.is_none();
        self.catching_up && self.parts == 1
    }
}

impl PullRequestList {
    fn new(backend: Backend<dyn ForgeBackend>, remotes: Vec<String>) -> Self {
        Self {
            backend,
            remotes,
            repository: None,
            pulls: None,
            total: 0,
            ended: None,
            round: None,
            reading: None,
            unread: None,
            came_with: HashMap::new(),
        }
    }

    /// The repository on the forge, once it's found.
    pub fn repository(&self) -> Option<&ForgeRepository> {
        self.repository.as_ref()
    }

    /// Finds the repository without reading its pull requests, or `None` when it's on no forge.
    pub fn find_repository(&self, cx: &App) -> Task<Option<ForgeRepository>> {
        if let Some(known) = &self.repository {
            return Task::ready(Some(known.clone()));
        }
        let remotes = self.remotes.clone();
        let found = (self.backend).try_call(move |forge| forge.find(&remotes), cx);
        cx.background_executor()
            .spawn(async move { found.await.flatten() })
    }

    /// How to sign in to the forge.
    pub fn sign_in(&self) -> ForgeSignIn {
        self.backend.known(ForgeBackend::sign_in)
    }

    /// The hosts its remotes are on, each once. A remote that's a folder has none, and
    /// [`crate::remote_key`] writes a Windows drive as a host of one letter.
    pub fn hosts(&self) -> Vec<&str> {
        let mut hosts: Vec<_> = (self.remotes.iter())
            .filter_map(|remote| Some(remote.split_once('/')?.0))
            .filter(|host| host.len() > 1 && !host.starts_with('.'))
            .collect();
        hosts.sort_unstable();
        hosts.dedup();
        hosts
    }

    /// Whether the repository has no remotes.
    pub fn is_local(&self) -> bool {
        self.remotes.is_empty()
    }

    /// The ones read so far, or `None` until the first of them are.
    pub fn pulls(&self) -> Option<&PullRequests> {
        self.pulls.as_ref()
    }

    /// How many are open, counting those that aren't read yet.
    pub fn total(&self) -> usize {
        self.total
    }

    /// When the forge was last asked for a list that was then read to its end. Until there is
    /// one, [`Self::pulls`] can lack some.
    pub fn read_at(&self) -> Option<SystemTime> {
        Some(self.ended.as_ref()?.started)
    }

    /// Whether every open one was read at least once.
    pub fn is_whole(&self) -> bool {
        self.ended.is_some()
    }

    /// How many of [`Self::total`] are still to come the first time they're read.
    pub fn missing(&self) -> usize {
        match self.is_whole() {
            true => 0,
            false => {
                let read = self.pulls.as_ref().map_or(0, |pulls| pulls.open.len());
                self.total.saturating_sub(read)
            }
        }
    }

    /// One read again unasked isn't while [`Self::unread`] still says why it failed.
    pub fn is_reading(&self) -> bool {
        self.reading.is_some() && self.unread.is_none()
    }

    /// How many of [`Self::total`] this round has read, or `None` before its first part and while
    /// none runs.
    pub fn progress(&self) -> Option<usize> {
        let round = self.round.as_ref().filter(|round| round.parts > 0)?;
        self.is_reading().then(|| round.read.len().min(self.total))
    }

    /// Why the last round stopped, until the forge answers the next one or [`Self::read`] is told
    /// to try again.
    pub fn unread(&self) -> Option<&Unread> {
        self.unread.as_ref()
    }

    /// Reads the list again from `now`, or the rest of it when that stopped partway. Does nothing
    /// while it's being read. A failure shows in [`Self::unread`], so its notice never toasts.
    pub fn read(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        if self.unread.take().is_some() {
            cx.notify();
        }
        self.start_round(now, cx);
    }

    /// The pull request that `commit` came with, which doesn't have to be open. `None` when the forge
    /// knows of none or can't say, so that's asked again the next time.
    pub fn came_with(
        &self,
        commit: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Option<PullRequestSummary>> {
        if let Some(pull) = self.came_with.get(&commit) {
            return Task::ready(Some(pull.clone()));
        }
        let found = match self.repository.clone() {
            Some(known) => Task::ready(Some(Some(known))),
            None => {
                let remotes = self.remotes.clone();
                (self.backend).try_call(move |forge| forge.find(&remotes), cx)
            }
        };
        cx.spawn(async move |this, cx| {
            let repository = found.await??;
            let asked = this.update(cx, |this, cx| {
                this.repository = Some(repository.clone());
                let commit = commit.clone();
                (this.backend).try_call(move |forge| forge.came_with(&repository, &commit), cx)
            });
            let pull = asked.ok()?.await??;
            this.update(cx, |this, _| this.came_with.insert(commit, pull.clone()))
                .ok();
            Some(pull)
        })
    }

    /// Reads all of it again, since something in it just changed. What this round has so far can be
    /// from before that.
    fn start_over(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        self.reading = None;
        self.round = None;
        self.start_round(now, cx);
    }

    fn start_round(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            return;
        }
        self.round.get_or_insert_with(|| Round::new(now));
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read_parts(&this, cx).await;
            this.update(cx, |this, cx| this.end_round(read, cx)).ok();
        }));
        cx.notify();
    }

    /// [`Self::read`], unless what's read is recent enough or trying again can't help yet, for
    /// when someone comes back to the list. Why it failed stays, since nobody asked for this.
    pub fn read_if_old(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        let old = match (&self.unread, &self.ended) {
            (Some(Unread::NotOnForge), _) => false,
            (Some(Unread::Problem(problem)), _) => problem.may_be_over(now),
            (Some(_), _) | (None, None) => true,
            (None, Some(Ended { started, parts })) => {
                let parts = u32::try_from(*parts).unwrap_or(u32::MAX);
                let fresh = FRESH_AT_LEAST.max(FRESH_PER_PART.saturating_mul(parts));
                now.duration_since(*started).is_ok_and(|age| age >= fresh)
            }
        };
        if old {
            self.start_round(now, cx);
        }
    }

    /// Looks again until something is read, since signing in can change the answer.
    fn find(&mut self, cx: &mut Context<Self>) -> Task<Result<Option<ForgeRepository>>> {
        if let Some(known) = self.repository.clone().filter(|_| self.pulls.is_some()) {
            return Task::ready(Ok(Some(known)));
        }
        let remotes = self.remotes.clone();
        self.call(move |forge| forge.find(&remotes), cx)
    }

    fn next_part(
        &mut self,
        repository: ForgeRepository,
        cx: &mut Context<Self>,
    ) -> Task<Result<PullRequestPart>> {
        self.repository = Some(repository.clone());
        let next = self.round.as_ref().and_then(|round| round.next.clone());
        self.call(
            move |forge| forge.open_pull_requests(&repository, next.as_ref()),
            cx,
        )
    }

    fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&(dyn ForgeBackend + 'static)) -> Result<T> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let failure = Failure::quiet("Couldn't read pull requests");
        self.backend.call(failure, work, cx)
    }

    /// Returns whether `part` was the last.
    fn take(&mut self, part: PullRequestPart, cx: &mut Context<Self>) -> bool {
        self.unread = None;
        let round = self.round.as_mut();
        let last = round.is_none_or(|round| round.note(&part));
        self.total = part.total;
        self.pulls.get_or_insert_default().add(part);
        cx.notify();
        last
    }

    fn end_round(&mut self, read: Result<(), Unread>, cx: &mut Context<Self>) {
        self.reading = None;
        match read {
            Ok(()) => {
                if let (Some(round), Some(pulls)) = (self.round.take(), &mut self.pulls) {
                    pulls.keep(&round.read);
                    self.ended = Some(Ended {
                        started: round.started,
                        parts: round.parts,
                    });
                }
            }
            Err(unread) => {
                // The forge may have refused where the next part starts, so that's not kept.
                let goes_on = matches!(unread, Unread::Problem(_));
                self.round.take_if(|round| !goes_on || round.parts == 0);
                self.unread = Some(unread);
            }
        }
        cx.notify();
    }
}

async fn read_parts(this: &WeakEntity<PullRequestList>, cx: &mut AsyncApp) -> Result<(), Unread> {
    let found = this.update(cx, |this, cx| this.find(cx))?.await?;
    let repository = found.ok_or(Unread::NotOnForge)?;
    loop {
        let part = this.update(cx, |this, cx| this.next_part(repository.clone(), cx))?;
        let part = part.await?;
        if this.update(cx, |this, cx| this.take(part, cx))? {
            return Ok(());
        }
    }
}

#[cfg(any(test, feature = "fixtures"))]
pub(crate) mod samples;
#[cfg(test)]
mod tests;
