//! The language servers started for each worktree, and the documents each one analyzes.
//!
//! A server starts the first time a document in its language opens in a trusted repository, so a
//! review of files no server covers never starts one. One that fails to start, or stops, isn't
//! tried again until it's turned off and on, or replaced, so a broken server can't flood the
//! notices.
//!
//! Each project chooses which of a language group's servers runs, if any, and the options it
//! starts with. Changing either stops the servers no longer wanted, which also gives one that
//! failed another try. So does adding, replacing or removing plugins, whose servers come and go
//! while Tarkka runs.
//!
//! The title bar shows what a worktree's servers are busy with: one starting, which can take
//! minutes the first time, or work one says it's doing, such as indexing. It also shows the
//! items a running one has there, until it takes them off or stops.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Result, anyhow};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc,
    future::{self, BoxFuture},
};
use gpui::{Context, Entity, Task, WeakEntity};
use language::{Capability, ProviderRegistration, Registry};

use super::{ProjectId, Projects, Trust};
use crate::{
    Backend, Document, ItemsReceiver, LanguageGroup, LanguageServerBackend, LanguageSession,
    Notice, Notices, Origin, ProgressUpdate, ServerItem, ServerOptions, ServerProgress,
    ServerProvider, Severity, Started, SuppliedFile,
};

/// How long after a server's items are drawn they can be drawn again.
const ITEMS_APART: Duration = Duration::from_millis(100);

pub(super) struct LanguageServers {
    backend: Backend<dyn LanguageServerBackend>,
    providers: Vec<ServerProvider>,
    /// By worktree and provider ID.
    sessions: HashMap<(PathBuf, String), Slot>,
    /// What each session in `sessions` started as, and with which options.
    started_with: HashMap<(PathBuf, String), (Option<ServerProvider>, ServerOptions)>,
    /// What the next work a server begins is numbered, so the latest begun shows.
    next_work: u64,
    /// What the next start is numbered, so work a replaced start reports is ignored.
    next_start: u64,
}

/// What a worktree's servers are busy with, for the title bar.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerWork {
    /// What's happening, such as "rust-analyzer: Indexing".
    pub label: String,
    /// How far along it is, from 0 to 1, when that's known.
    pub fraction: Option<f32>,
}

/// What one of a worktree's servers shows in the title bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerItems {
    /// The server's provider ID.
    pub provider: String,
    /// What the server is called.
    pub server: String,
    /// At least one.
    pub items: Vec<ServerItem>,
}

/// Which server analyzes each group of languages in a project, and the options each server
/// starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerChoices {
    /// By group ID: the chosen server's provider ID, or `None` for none. A group that isn't
    /// listed, or names a server it doesn't have, uses its first.
    pub servers: HashMap<String, Option<String>>,
    /// The provider IDs of servers that are off, as their plugin is, and never chosen.
    pub off: BTreeSet<String>,
    /// By provider ID, then option key. An option that isn't listed, or holds a value it doesn't
    /// offer, has its default.
    pub options: HashMap<String, ServerOptions>,
}

/// The work a server's doing, by its ID, each with the number it began as.
type Work = Vec<(String, u64, ServerProgress)>;

/// The work begun last, with its number.
fn latest(work: &Work) -> Option<(u64, &ServerProgress)> {
    (work.iter())
        .max_by_key(|(_, begun, _)| *begun)
        .map(|(_, begun, progress)| (*begun, progress))
}

enum Slot {
    /// With the documents waiting for it. Dropping the slot drops `start`, so a start that was
    /// stopped or replaced never fills the slot that follows it, and its failure goes unreported.
    Starting {
        waiting: Vec<WeakEntity<Document>>,
        start: Task<()>,
        /// Which start it is.
        number: u64,
        work: Work,
    },
    Running {
        session: Arc<dyn LanguageSession>,
        /// The start it came from.
        number: u64,
        work: Work,
        /// What it shows in the title bar.
        items: Vec<ServerItem>,
    },
    /// It failed to start or stopped.
    Failed,
}

impl Projects {
    /// Analyzes documents with the servers `backend` starts, from now on. Each server becomes a
    /// semantic provider for its languages, under the languages given to [`Self::set_languages`].
    pub fn set_language_servers(
        &mut self,
        backend: Arc<dyn LanguageServerBackend>,
        cx: &mut Context<Self>,
    ) {
        self.language_servers = Some(LanguageServers {
            providers: backend.providers(),
            backend: Backend::new(backend, Origin::Language),
            sessions: HashMap::new(),
            started_with: HashMap::new(),
            next_work: 0,
            next_start: 0,
        });
        self.set_languages(self.configured_languages.clone(), cx);
    }

    /// `registry` with every server installed as the semantic provider for its languages.
    pub(super) fn with_language_servers(&self, registry: &Arc<Registry>) -> Arc<Registry> {
        let Some(servers) = &self.language_servers else {
            return registry.clone();
        };
        let mut registry = Registry::clone(registry);
        for provider in &servers.providers {
            for language in &provider.languages {
                // A language this build doesn't recognize, or one a configuration already gave
                // this provider, keeps the registration it has.
                registry
                    .add_provider(
                        language,
                        ProviderRegistration {
                            id: provider.id.clone(),
                            capabilities: vec![Capability::Semantic],
                            priority: 0,
                        },
                    )
                    .ok();
            }
        }
        Arc::new(registry)
    }

    /// Chooses the servers that analyze each project and the options they start with, from now
    /// on. A server a project no longer chooses, or now starts with other options, stops, and
    /// each document moves to the server it now wants.
    pub fn set_server_choices(
        &mut self,
        choices: impl IntoIterator<Item = (ProjectId, ServerChoices)>,
        cx: &mut Context<Self>,
    ) {
        if self.keep_server_choices(choices) {
            self.restart_changed_language_servers(cx);
            cx.notify();
        }
    }

    /// Returns whether any changed.
    fn keep_server_choices(
        &mut self,
        choices: impl IntoIterator<Item = (ProjectId, ServerChoices)>,
    ) -> bool {
        let mut changed = false;
        for (project, choices) in choices {
            if self.server_choices.get(&project) != Some(&choices) {
                self.server_choices.insert(project, choices);
                changed = true;
            }
        }
        changed
    }

    /// Follows the servers the backend has now, with each project's `choices` among them. Servers
    /// that are gone or were replaced stop, and documents move to the ones they now want.
    pub fn refresh_language_servers(
        &mut self,
        providers: Vec<ServerProvider>,
        choices: impl IntoIterator<Item = (ProjectId, ServerChoices)>,
        cx: &mut Context<Self>,
    ) {
        self.keep_server_choices(choices);
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        servers.providers = providers;
        // First, or a document would go on asking for a server that's gone.
        self.follow_languages(cx);
        self.restart_changed_language_servers(cx);
        cx.notify();
    }

    /// The choices for the project `worktree` is in, once settings made them.
    fn choices_for(&self, worktree: &Path) -> Option<&ServerChoices> {
        let project = self.projects.iter().find(|project| {
            let repository = &project.repository;
            repository.root == worktree || repository.worktrees.iter().any(|it| it.path == worktree)
        })?;
        self.server_choices.get(&project.id)
    }

    /// The server `worktree`'s project chose for each language a server analyzes, by canonical
    /// language ID, or `None` where it chose none.
    fn chosen_servers(&self, worktree: &Path) -> HashMap<String, Option<String>> {
        let Some(servers) = &self.language_servers else {
            return HashMap::new();
        };
        let choices = self.choices_for(worktree);
        let mut chosen = HashMap::new();
        for provider in &servers.providers {
            let server = chosen_server(&servers.providers, &provider.group, choices);
            for language in &provider.languages {
                if let Some(id) = self.languages.language(language) {
                    chosen.insert(id.as_str().to_owned(), server.clone());
                }
            }
        }
        chosen
    }

    fn server_options(&self, worktree: &Path, provider: &str) -> ServerOptions {
        let known = self
            .language_servers
            .iter()
            .flat_map(|servers| &servers.providers)
            .find(|known| known.id == provider);
        let chosen = self
            .choices_for(worktree)
            .and_then(|choices| choices.options.get(provider));
        known
            .into_iter()
            .flat_map(|known| &known.options)
            .map(|option| {
                let value = chosen
                    .and_then(|chosen| chosen.get(&option.key))
                    .filter(|value| option.accepts(value));
                let value = value.cloned().unwrap_or_else(|| option.default_value());
                (option.key.clone(), value)
            })
            .collect()
    }

    /// Stops each server its worktree's project no longer chooses, or now starts with other
    /// options, closing the documents open in it first, then opens each document in the server
    /// it now wants. A server stopped on purpose posts no notice.
    fn restart_changed_language_servers(&mut self, cx: &mut Context<Self>) {
        let Some(servers) = &self.language_servers else {
            return;
        };
        let stopping: Vec<_> = servers
            .sessions
            .keys()
            .filter(|key| {
                let (worktree, provider) = key;
                let group = servers.providers.iter().find(|known| known.id == *provider);
                let choices = self.choices_for(worktree);
                let chosen = group
                    .and_then(|known| chosen_server(&servers.providers, &known.group, choices));
                chosen.as_deref() != Some(provider.as_str())
                    || servers.started_with.get(*key)
                        != Some(&(group.cloned(), self.server_options(worktree, provider)))
            })
            .cloned()
            .collect();
        let documents: Vec<_> = self
            .open_documents(cx)
            .map(|(worktree, _, document)| (worktree.to_path_buf(), document))
            .collect();
        for (worktree, document) in documents {
            let chosen = self.chosen_servers(&worktree);
            let attached = document.read(cx).language_server().map(str::to_owned);
            let stops = attached.is_some_and(|provider| stopping.contains(&(worktree, provider)));
            document.update(cx, |document, cx| {
                if stops {
                    document.detach_language_server(cx);
                }
                document.choose_language_servers(chosen, cx);
            });
        }
        if let Some(servers) = &mut self.language_servers {
            for key in stopping {
                servers.sessions.remove(&key);
                servers.started_with.remove(&key);
            }
        }
        self.attach_language_servers(cx);
    }

    pub(super) fn attach_language_servers(&mut self, cx: &mut Context<Self>) {
        let documents: Vec<_> = self
            .open_documents(cx)
            .map(|(worktree, _, document)| (worktree.to_path_buf(), document))
            .collect();
        for (worktree, document) in documents {
            self.attach_language_server(&worktree, &document, cx);
        }
    }

    /// Opens `document` in its worktree's server for its language, starting the server first
    /// when none is running. Nothing starts in a repository that isn't trusted.
    pub(super) fn attach_language_server(
        &mut self,
        worktree: &Path,
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        let chosen = self.chosen_servers(worktree);
        document.update(cx, |document, cx| {
            document.choose_language_servers(chosen, cx)
        });
        if self.trust(worktree) == Trust::Restricted {
            return;
        }
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let Some(provider) = document.read(cx).wanted_language_server() else {
            return;
        };
        if document.read(cx).language_server() == Some(provider.as_str()) {
            return;
        }
        let key = (worktree.to_path_buf(), provider.clone());
        match servers.sessions.get_mut(&key) {
            Some(Slot::Running { session, .. }) if session.is_running() => {
                let session = session.clone();
                document.update(cx, |document, cx| {
                    document.attach_language_server(&provider, &session, cx)
                });
            }
            Some(Slot::Starting { waiting, .. }) => {
                if !waiting
                    .iter()
                    .any(|waits| waits.entity_id() == document.entity_id())
                {
                    waiting.push(document.downgrade());
                }
            }
            Some(Slot::Failed) => {}
            // Never started, or stopped without telling yet.
            Some(Slot::Running { .. }) | None => self.start_language_server(key, document, cx),
        }
    }

    /// The text of `file`, which `server` supplies, by provider ID, from the one running for
    /// `worktree`.
    pub(super) fn supplied_text(
        &self,
        worktree: &Path,
        server: &str,
        file: &SuppliedFile,
    ) -> BoxFuture<'static, Result<String>> {
        let servers = self.language_servers.as_ref();
        let slot = servers.and_then(|servers| {
            let key = (worktree.to_path_buf(), server.to_owned());
            servers.sessions.get(&key)
        });
        match slot {
            Some(Slot::Running { session, .. }) if session.is_running() => {
                session.supplied_text(file)
            }
            _ => {
                let mut providers = servers.iter().flat_map(|servers| &servers.providers);
                let known = providers.find(|known| known.id == server);
                let label = known.map_or(server, |known| known.label.as_str());
                let why = anyhow!("{label} has its text, and isn't running");
                future::ready(Err(why)).boxed()
            }
        }
    }

    /// Tells each server running for `worktree` that any of its files may have changed on disk.
    pub(super) fn language_server_files_changed(&self, worktree: &Path) {
        let Some(servers) = &self.language_servers else {
            return;
        };
        for ((at, _), slot) in &servers.sessions {
            if at == worktree
                && let Slot::Running { session, .. } = slot
                && session.is_running()
            {
                session.files_changed(None);
            }
        }
    }

    /// Stops the servers of worktrees that are no longer trusted, closing the documents open in
    /// them first. A server stopped on purpose posts no notice.
    pub(super) fn stop_untrusted_language_servers(&mut self, cx: &mut Context<Self>) {
        let Some(servers) = &self.language_servers else {
            return;
        };
        let stopping: Vec<_> = servers
            .sessions
            .keys()
            .filter(|(worktree, _)| self.trust(worktree) == Trust::Restricted)
            .cloned()
            .collect();
        let documents: Vec<_> = self
            .open_documents(cx)
            .filter(|(worktree, _, _)| self.trust(worktree) == Trust::Restricted)
            .map(|(_, _, document)| document)
            .collect();
        for document in documents {
            document.update(cx, |document, cx| document.detach_language_server(cx));
        }
        if let Some(servers) = &mut self.language_servers {
            for key in stopping {
                servers.sessions.remove(&key);
                servers.started_with.remove(&key);
            }
        }
    }

    fn start_language_server(
        &mut self,
        key: (PathBuf, String),
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        let options = self.server_options(&key.0, &key.1);
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let known = (servers.providers.iter()).find(|provider| provider.id == key.1);
        let label = known.map_or_else(|| key.1.clone(), |provider| provider.label.clone());
        let started = (known.cloned(), options.clone());
        servers.started_with.insert(key.clone(), started);
        let number = servers.next_start;
        servers.next_start += 1;
        let backend = servers.backend.clone();
        let title = format!("Couldn't start {label}");
        let (progress, mut updates) = mpsc::unbounded();
        // Until the server stops, which drops its end.
        cx.spawn({
            let key = key.clone();
            async move |this, cx| {
                while let Some(update) = updates.next().await {
                    let updated = this.update(cx, |this, cx| {
                        this.language_server_progressed(&key, number, update, cx)
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
        // The server runs what's in the worktree now, so trust is checked again there too.
        let checked = self.call_git(&key.0, title.clone(), |_, _, trust| Ok(trust), cx);
        let start = cx.spawn({
            let key = key.clone();
            async move |this, cx| {
                if checked.await.ok() != Some(Trust::Trusted) {
                    this.update(cx, |this, _| this.forget_starting(&key)).ok();
                    return;
                }
                let (worktree, provider) = &key;
                let started = cx.update(|cx| {
                    backend.wait(
                        title,
                        |backend| backend.start(worktree, provider, &options, progress),
                        cx,
                    )
                });
                let started = started.await;
                this.update(cx, |this, cx| {
                    this.language_server_started(key, label, started, cx)
                })
                .ok();
            }
        });
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let waiting = vec![document.downgrade()];
        let starting = Slot::Starting {
            waiting,
            start,
            number,
            work: Work::new(),
        };
        servers.sessions.insert(key, starting);
    }

    /// Leaves the server at `key` as if it never started, so a document opened later tries again.
    fn forget_starting(&mut self, key: &(PathBuf, String)) {
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        servers.started_with.remove(key);
        if let Some(Slot::Starting { start, .. }) = servers.sessions.remove(key) {
            // This is `start` finishing, so it has nothing left to cancel.
            start.detach();
        }
    }

    fn language_server_started(
        &mut self,
        key: (PathBuf, String),
        label: String,
        started: Result<Started>,
        cx: &mut Context<Self>,
    ) {
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let (waiting, number, work) = match servers.sessions.remove(&key) {
            // This is `start` finishing, so it has nothing left to cancel.
            Some(Slot::Starting {
                waiting,
                start,
                number,
                work,
            }) => {
                start.detach();
                (waiting, number, work)
            }
            // Replaced meanwhile, as by a new backend.
            Some(slot) => {
                servers.sessions.insert(key, slot);
                return;
            }
            None => return,
        };
        // A failure to start is reported by the backend call.
        let Ok(Started {
            session,
            stopped,
            items,
        }) = started
        else {
            servers.sessions.insert(key, Slot::Failed);
            return;
        };
        servers.sessions.insert(
            key.clone(),
            Slot::Running {
                session: session.clone(),
                number,
                work,
                items: Vec::new(),
            },
        );
        Self::show_items_from(items, key.clone(), number, cx);
        let provider = key.1.clone();
        let running = Arc::downgrade(&session);
        cx.spawn(async move |this, cx| {
            // A session dropped without stopping says nothing.
            let Ok(reason) = stopped.await else {
                return;
            };
            let notice = Notice {
                severity: Severity::Error,
                origin: Origin::Language,
                title: format!("{label} stopped").into(),
                detail: Some(reason.into()),
            };
            this.update(cx, |this, cx| {
                // A server started since, as for a file opened before this was heard, keeps
                // its slot.
                if let Some(servers) = &mut this.language_servers
                    && let Some(slot) = servers.sessions.get_mut(&key)
                    && matches!(slot, Slot::Running { session, .. } if running.ptr_eq(&Arc::downgrade(session)))
                {
                    *slot = Slot::Failed;
                }
                Notices::post(notice, cx);
            })
            .ok();
        })
        .detach();
        for document in waiting.iter().filter_map(WeakEntity::upgrade) {
            document.update(cx, |document, cx| {
                document.attach_language_server(&provider, &session, cx)
            });
        }
    }
}

impl Projects {
    /// What the servers for `worktree` are busy with, if anything: one starting, or else the
    /// work one began last and hasn't finished.
    pub fn language_server_work(&self, worktree: &Path) -> Option<ServerWork> {
        let servers = self.language_servers.as_ref()?;
        let label = |provider: &str| servers.label(provider);
        let doing = |provider: &str, progress: &ServerProgress| ServerWork {
            label: format!("{}: {}", label(provider), progress.title),
            fraction: progress.fraction,
        };
        let mut starting: Vec<_> = servers
            .sessions
            .iter()
            .filter(|((at, _), _)| at == worktree)
            .filter_map(|((_, provider), slot)| match slot {
                Slot::Starting { work, .. } => Some((provider, work)),
                _ => None,
            })
            .collect();
        starting.sort_by_key(|(provider, _)| *provider);
        if let Some((provider, work)) = starting.first() {
            return Some(match latest(work) {
                Some((_, progress)) => doing(provider, progress),
                None => ServerWork {
                    label: format!("Starting {}", label(provider)),
                    fraction: None,
                },
            });
        }
        let ((_, provider), progress) = servers
            .sessions
            .iter()
            .filter(|((at, _), _)| at == worktree)
            .filter_map(|(key, slot)| match slot {
                Slot::Running { work, .. } => latest(work).map(|latest| (key, latest)),
                _ => None,
            })
            .max_by_key(|(_, (begun, _))| *begun)
            .map(|(key, (_, progress))| (key, progress))?;
        Some(doing(provider, progress))
    }

    /// What the servers for `worktree` show in the title bar, by server, for those that show
    /// anything.
    pub fn language_server_items(&self, worktree: &Path) -> Vec<ServerItems> {
        let Some(servers) = &self.language_servers else {
            return Vec::new();
        };
        let mut shown: Vec<_> = (servers.sessions.iter())
            .filter(|((at, _), _)| at == worktree)
            .filter_map(|((_, provider), slot)| match slot {
                Slot::Running { items, .. } if !items.is_empty() => Some(ServerItems {
                    provider: provider.clone(),
                    server: servers.label(provider),
                    items: items.clone(),
                }),
                _ => None,
            })
            .collect();
        // Two plugins can call their servers the same.
        shown.sort_by(|a, b| (&a.server, &a.provider).cmp(&(&b.server, &b.provider)));
        shown
    }

    /// Tells the server `provider` for `worktree` that the action `action` of its item `item` was
    /// clicked, unless it stopped.
    pub fn act_on_language_server_item(
        &self,
        worktree: &Path,
        provider: &str,
        item: &str,
        action: &str,
    ) {
        let servers = self.language_servers.as_ref();
        let key = (worktree.to_path_buf(), provider.to_owned());
        if let Some(Slot::Running { session, .. }) =
            servers.and_then(|servers| servers.sessions.get(&key))
        {
            session.act_on_item(item, action);
        }
    }

    /// Shows what arrives on `items` as those of the server at `key`, from the start `number`,
    /// until the server stops, which drops its end. A server that keeps changing them has them
    /// drawn again only so often.
    fn show_items_from(
        mut items: ItemsReceiver,
        key: (PathBuf, String),
        number: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(items) = items.next().await {
                let updated = this.update(cx, |this, cx| {
                    this.set_language_server_items(&key, number, items, cx)
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(ITEMS_APART).await;
            }
        })
        .detach();
    }

    /// Shows `items` as those of the server at `key`, if it's still from the start `number`.
    fn set_language_server_items(
        &mut self,
        key: &(PathBuf, String),
        number: u64,
        items: Vec<ServerItem>,
        cx: &mut Context<Self>,
    ) {
        let servers = self.language_servers.as_mut();
        if let Some(Slot::Running {
            number: at,
            items: shown,
            ..
        }) = servers.and_then(|servers| servers.sessions.get_mut(key))
            && *at == number
            && *shown != items
        {
            *shown = items;
            cx.notify();
        }
    }

    /// Applies `update` to the work of the server at `key`, if it's still from the start
    /// `number`.
    fn language_server_progressed(
        &mut self,
        key: &(PathBuf, String),
        number: u64,
        update: ProgressUpdate,
        cx: &mut Context<Self>,
    ) {
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let work = match servers.sessions.get_mut(key) {
            Some(
                Slot::Starting {
                    number: at, work, ..
                }
                | Slot::Running {
                    number: at, work, ..
                },
            ) if *at == number => work,
            _ => return,
        };
        let known = work.iter().position(|(id, _, _)| *id == update.id);
        match (known, update.progress) {
            (Some(index), Some(progress)) => work[index].2 = progress,
            (Some(index), None) => {
                work.remove(index);
            }
            (None, Some(progress)) => {
                work.push((update.id, servers.next_work, progress));
                servers.next_work += 1;
            }
            (None, None) => return,
        }
        cx.notify();
    }

    /// Shows the server `provider` running in `worktree`, doing `progress`, as if it had just
    /// said so.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_language_server_work(
        &mut self,
        worktree: &Path,
        provider: &str,
        progress: ServerProgress,
        cx: &mut Context<Self>,
    ) {
        let servers = self.show_language_server(worktree, provider, cx);
        let begun = servers.next_work;
        servers.next_work += 1;
        let key = (worktree.to_path_buf(), provider.to_owned());
        if let Some(Slot::Running { work, .. }) = servers.sessions.get_mut(&key) {
            *work = vec![("shown".to_owned(), begun, progress)];
        }
    }

    /// Shows the server `provider` running in `worktree` with `items`, as if it had just set them.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_language_server_items(
        &mut self,
        worktree: &Path,
        provider: &str,
        items: Vec<ServerItem>,
        cx: &mut Context<Self>,
    ) {
        let servers = self.show_language_server(worktree, provider, cx);
        let key = (worktree.to_path_buf(), provider.to_owned());
        if let Some(Slot::Running { number, .. }) = servers.sessions.get(&key) {
            let number = *number;
            self.set_language_server_items(&key, number, items, cx);
        }
    }

    /// Has the fake server `provider` running in `worktree`, unless one is.
    #[cfg(any(test, feature = "fixtures"))]
    fn show_language_server(
        &mut self,
        worktree: &Path,
        provider: &str,
        cx: &mut Context<Self>,
    ) -> &mut LanguageServers {
        let backend: Arc<dyn LanguageServerBackend> =
            Arc::new(crate::fixtures::FakeLanguageServers);
        let servers = self
            .language_servers
            .get_or_insert_with(|| LanguageServers {
                providers: backend.providers(),
                backend: Backend::new(backend.clone(), Origin::Language),
                sessions: HashMap::new(),
                started_with: HashMap::new(),
                next_work: 0,
                next_start: 0,
            });
        let key = (worktree.to_path_buf(), provider.to_owned());
        if let Some(Slot::Running { .. }) = servers.sessions.get(&key) {
            return servers;
        }
        let started = backend
            .start(
                worktree,
                provider,
                &ServerOptions::new(),
                mpsc::unbounded().0,
            )
            .now_or_never()
            .expect("a fake server starts at once")
            .expect("the fake servers have it");
        let number = servers.next_start;
        servers.next_start += 1;
        Self::show_items_from(started.items, key.clone(), number, cx);
        servers.sessions.insert(
            key,
            Slot::Running {
                session: started.session,
                number,
                work: Work::new(),
                items: Vec::new(),
            },
        );
        servers
    }
}

impl LanguageServers {
    /// What the server `provider` is called.
    fn label(&self, provider: &str) -> String {
        (self.providers.iter())
            .find(|known| known.id == provider)
            .map_or(provider, |known| known.label.as_str())
            .to_owned()
    }
}

/// The server chosen for `group` among those that aren't off: the one `choices` names, the group's
/// first when they name none it has, or `None` when they turn the group off.
fn chosen_server(
    providers: &[ServerProvider],
    group: &LanguageGroup,
    choices: Option<&ServerChoices>,
) -> Option<String> {
    let mut offered = providers
        .iter()
        .filter(|provider| provider.group.id == group.id)
        .filter(|provider| choices.is_none_or(|choices| !choices.off.contains(&provider.id)))
        .map(|provider| &provider.id);
    let first = offered.clone().next().cloned();
    match choices.and_then(|choices| choices.servers.get(&group.id)) {
        Some(None) => None,
        Some(Some(chosen)) if offered.any(|id| id == chosen) => Some(chosen.clone()),
        _ => first,
    }
}

#[cfg(test)]
mod tests;
