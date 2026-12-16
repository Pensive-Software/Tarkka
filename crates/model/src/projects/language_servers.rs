//! The language servers started for each worktree, and the documents each one analyzes.
//!
//! A server starts the first time a document in its language opens in a trusted repository, so
//! a review of files no server covers never starts one. One that fails to start, or stops, isn't tried again until
//! Tarkka restarts, so a broken server can't flood the notices.
//!
//! Each project chooses which of a language group's servers runs, if any, and the options it
//! starts with. Changing either stops the servers no longer wanted, which also gives one that
//! failed another try.
//!
//! The title bar shows what a worktree's servers are busy with: one starting, which can take
//! minutes the first time, or work one says it's doing, such as indexing.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use futures::StreamExt as _;
use gpui::{Context, Entity, Task, WeakEntity};
use language::{Capability, ProviderRegistration, Registry};

use super::{ProjectId, Projects, Trust};
use crate::{
    Backend, Document, LanguageGroup, LanguageServerBackend, LanguageSession, Notice, Notices,
    Origin, ProgressUpdate, ServerOptions, ServerProgress, ServerProvider, Severity, Started,
};

pub(super) struct LanguageServers {
    backend: Backend<dyn LanguageServerBackend>,
    providers: Vec<ServerProvider>,
    /// By worktree and provider ID.
    sessions: HashMap<(PathBuf, String), Slot>,
    /// The options each session in `sessions` started with.
    started_with: HashMap<(PathBuf, String), ServerOptions>,
    /// What the next work a server begins is numbered, so the latest begun shows.
    next_work: u64,
}

/// What a worktree's servers are busy with, for the title bar.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerWork {
    /// What's happening, such as "rust-analyzer: Indexing".
    pub label: String,
    /// How far along it is, from 0 to 1, when that's known.
    pub fraction: Option<f32>,
}

/// Which server analyzes each group of languages in a project, and the options each server
/// starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerChoices {
    /// By group ID: the chosen server's provider ID, or `None` for none. A group that isn't
    /// listed, or names a server it doesn't have, uses its first.
    pub servers: HashMap<String, Option<String>>,
    /// By provider ID, then option key. An option that isn't listed, or holds a value it doesn't
    /// offer, has its default.
    pub options: HashMap<String, ServerOptions>,
}

enum Slot {
    /// With the documents waiting for it. Dropping the slot drops `start`, so a start that was
    /// stopped or replaced never fills the slot that follows it, and its failure goes unreported.
    Starting {
        waiting: Vec<WeakEntity<Document>>,
        start: Task<()>,
    },
    Running {
        session: Arc<dyn LanguageSession>,
        /// The work it's doing, by its ID, each with the number it began as.
        work: Vec<(String, u64, ServerProgress)>,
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
        let mut changed = false;
        for (project, choices) in choices {
            if self.server_choices.get(&project) != Some(&choices) {
                self.server_choices.insert(project, choices);
                changed = true;
            }
        }
        if changed {
            self.restart_changed_language_servers(cx);
            cx.notify();
        }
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

    /// The options `provider` starts with in `worktree`'s project.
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
                    .filter(|value| option.choices.iter().any(|(offered, _)| offered == *value))
                    .map_or(option.default_value(), String::as_str);
                (option.key.clone(), value.to_owned())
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
                        != Some(&self.server_options(worktree, provider))
            })
            .cloned()
            .collect();
        let documents: Vec<_> = self
            .open_documents()
            .map(|(worktree, _, document)| (worktree.to_path_buf(), document.clone()))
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

    /// Opens every open document that wants a server in it.
    pub(super) fn attach_language_servers(&mut self, cx: &mut Context<Self>) {
        let documents: Vec<_> = self
            .open_documents()
            .map(|(worktree, _, document)| (worktree.to_path_buf(), document.clone()))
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
            .open_documents()
            .filter(|(worktree, _, _)| self.trust(worktree) == Trust::Restricted)
            .map(|(_, _, document)| document.clone())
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
        let label = servers
            .providers
            .iter()
            .find(|provider| provider.id == key.1)
            .map_or_else(|| key.1.clone(), |provider| provider.label.clone());
        servers.started_with.insert(key.clone(), options.clone());
        let (worktree, provider) = key.clone();
        let started = servers.backend.wait(
            format!("Couldn't start {label}"),
            |backend| backend.start(&worktree, &provider, &options),
            cx,
        );
        let start = cx.spawn({
            let key = key.clone();
            async move |this, cx| {
                let started = started.await;
                this.update(cx, |this, cx| {
                    this.language_server_started(key, label, started, cx)
                })
                .ok();
            }
        });
        let waiting = vec![document.downgrade()];
        servers
            .sessions
            .insert(key, Slot::Starting { waiting, start });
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
        let waiting = match servers.sessions.remove(&key) {
            // This is `start` finishing, so it has nothing left to cancel.
            Some(Slot::Starting { waiting, start }) => {
                start.detach();
                waiting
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
            mut progress,
        }) = started
        else {
            servers.sessions.insert(key, Slot::Failed);
            return;
        };
        servers.sessions.insert(
            key.clone(),
            Slot::Running {
                session: session.clone(),
                work: Vec::new(),
            },
        );
        let provider = key.1.clone();
        let running = Arc::downgrade(&session);
        cx.spawn({
            let key = key.clone();
            let running = running.clone();
            async move |this, cx| {
                while let Some(update) = progress.next().await {
                    let updated = this.update(cx, |this, cx| {
                        this.language_server_progressed(&key, &running, update, cx)
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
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
        let label = |provider: &str| {
            servers
                .providers
                .iter()
                .find(|known| known.id == provider)
                .map_or(provider, |known| known.label.as_str())
                .to_owned()
        };
        let mut starting: Vec<_> = servers
            .sessions
            .iter()
            .filter(|((at, _), slot)| at == worktree && matches!(slot, Slot::Starting { .. }))
            .map(|((_, provider), _)| provider)
            .collect();
        starting.sort();
        if let Some(provider) = starting.first() {
            return Some(ServerWork {
                label: format!("Starting {}", label(provider)),
                fraction: None,
            });
        }
        let ((_, provider), progress) = servers
            .sessions
            .iter()
            .filter(|((at, _), _)| at == worktree)
            .filter_map(|(key, slot)| match slot {
                Slot::Running { work, .. } => Some(work.iter().map(move |work| (key, work))),
                _ => None,
            })
            .flatten()
            .max_by_key(|(_, (_, begun, _))| *begun)
            .map(|(key, (_, _, progress))| (key, progress))?;
        Some(ServerWork {
            label: format!("{}: {}", label(provider), progress.title),
            fraction: progress.fraction,
        })
    }

    /// Applies `update` to the work of the server at `key`, if it's still the one `running`.
    fn language_server_progressed(
        &mut self,
        key: &(PathBuf, String),
        running: &std::sync::Weak<dyn LanguageSession>,
        update: ProgressUpdate,
        cx: &mut Context<Self>,
    ) {
        let Some(servers) = &mut self.language_servers else {
            return;
        };
        let Some(Slot::Running { session, work }) = servers.sessions.get_mut(key) else {
            return;
        };
        if !running.ptr_eq(&Arc::downgrade(session)) {
            return;
        }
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
    ) {
        use futures::FutureExt as _;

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
            });
        let started = backend
            .start(worktree, provider, &ServerOptions::new())
            .now_or_never()
            .expect("a fake server starts at once")
            .expect("the fake servers have it");
        let work = vec![("shown".to_owned(), servers.next_work, progress)];
        servers.next_work += 1;
        servers.sessions.insert(
            (worktree.to_path_buf(), provider.to_owned()),
            Slot::Running {
                session: started.session,
                work,
            },
        );
    }
}

/// The server chosen for `group`: the one `choices` names, the group's first when they name none
/// it has, or `None` when they turn the group off.
fn chosen_server(
    providers: &[ServerProvider],
    group: &LanguageGroup,
    choices: Option<&ServerChoices>,
) -> Option<String> {
    let mut offered = providers
        .iter()
        .filter(|provider| provider.group.id == group.id)
        .map(|provider| &provider.id);
    let first = offered.clone().next().cloned();
    match choices.and_then(|choices| choices.servers.get(&group.id)) {
        Some(None) => None,
        Some(Some(chosen)) if offered.any(|id| id == chosen) => Some(chosen.clone()),
        _ => first,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    use futures::{
        FutureExt,
        channel::{mpsc, oneshot},
    };
    use gpui::{AppContext as _, TestAppContext};
    use text::TextSnapshot;

    use super::*;
    use crate::{
        FileEvent, FileKey, SessionFile, Source, Starting,
        fixtures::{
            self, FAKE_JAVA_SERVERS, FAKE_SERVER, FakeLanguageServers, LANGUAGE_SAMPLE,
            SYNTAX_SAMPLE, TARKKA, TARKKA_ROOT,
        },
    };

    /// The fake's server, which starts when a test lets it and stops when told.
    #[derive(Debug, Default)]
    struct Controlled {
        /// What lets each start finish.
        gates: Mutex<Vec<oneshot::Sender<()>>>,
        /// Each session's running flag, and what says it stopped.
        stops: Mutex<Vec<(Arc<AtomicBool>, oneshot::Sender<String>)>>,
        /// How many times any session heard files may have changed.
        changes_heard: Arc<AtomicUsize>,
        /// To each session's progress.
        progress: Mutex<Vec<mpsc::UnboundedSender<ProgressUpdate>>>,
    }

    impl LanguageServerBackend for Controlled {
        fn providers(&self) -> Vec<ServerProvider> {
            FakeLanguageServers.providers()
        }

        fn start(&self, worktree: &Path, provider: &str, options: &ServerOptions) -> Starting {
            let starting = FakeLanguageServers.start(worktree, provider, options);
            let (gate, opened) = oneshot::channel();
            self.gates.lock().unwrap().push(gate);
            let running = Arc::new(AtomicBool::new(true));
            let (stop, stopped) = oneshot::channel();
            self.stops.lock().unwrap().push((running.clone(), stop));
            let changes_heard = self.changes_heard.clone();
            let (progress, progress_receiver) = mpsc::unbounded();
            self.progress.lock().unwrap().push(progress);
            async move {
                opened.await.ok();
                let session = starting.await?.session;
                let session = Stoppable {
                    session,
                    running,
                    changes_heard,
                };
                Ok(Started {
                    session: Arc::new(session),
                    stopped,
                    progress: progress_receiver,
                })
            }
            .boxed()
        }
    }

    struct Stoppable {
        session: Arc<dyn LanguageSession>,
        running: Arc<AtomicBool>,
        changes_heard: Arc<AtomicUsize>,
    }

    impl LanguageSession for Stoppable {
        fn open(
            &self,
            path: &Path,
            language: &str,
            text: TextSnapshot,
        ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
            self.session.open(path, language, text)
        }

        fn is_running(&self) -> bool {
            self.running.load(Ordering::Acquire)
        }

        fn files_changed(&self, paths: Option<&[PathBuf]>) {
            assert_eq!(paths, None, "Tarkka doesn't know which files changed");
            self.changes_heard.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[gpui::test]
    async fn a_worktree_shows_its_server_starting_then_the_work_it_began_last(
        cx: &mut TestAppContext,
    ) {
        let servers = Arc::new(Controlled::default());
        let projects = cx.new(|_| fixtures::trusting(Arc::default()));
        projects.update(cx, |projects, cx| {
            projects.set_language_servers(servers.clone(), cx)
        });
        let key = FileKey {
            source: Source::Uncommitted,
            path: LANGUAGE_SAMPLE.into(),
        };
        projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key, cx)
            })
            .await
            .unwrap();
        let label = FakeLanguageServers
            .providers()
            .into_iter()
            .find(|provider| provider.id == FAKE_SERVER)
            .unwrap()
            .label;
        let shown = |worktree: &str, cx: &mut TestAppContext| {
            cx.run_until_parked();
            projects.read_with(cx, |projects, _| {
                projects.language_server_work(Path::new(worktree))
            })
        };
        let work = |label: String, fraction| Some(ServerWork { label, fraction });
        assert_eq!(
            shown(TARKKA_ROOT, cx),
            work(format!("Starting {label}"), None)
        );
        assert_eq!(shown("/elsewhere", cx), None);

        servers.gates.lock().unwrap().remove(0).send(()).unwrap();
        assert_eq!(shown(TARKKA_ROOT, cx), None);

        let report = |id: &str, title: Option<&str>, fraction| {
            let progress = title.map(|title| ServerProgress {
                title: title.into(),
                message: None,
                fraction,
            });
            servers.progress.lock().unwrap()[0]
                .unbounded_send(ProgressUpdate {
                    id: id.into(),
                    progress,
                })
                .unwrap();
        };
        report("loading", Some("Loading"), None);
        report("indexing", Some("Indexing"), Some(0.25));
        assert_eq!(
            shown(TARKKA_ROOT, cx),
            work(format!("{label}: Indexing"), Some(0.25))
        );
        // Work going on doesn't take the place of work begun since.
        report("loading", Some("Loading"), Some(0.5));
        report("indexing", Some("Indexing"), Some(0.75));
        assert_eq!(
            shown(TARKKA_ROOT, cx),
            work(format!("{label}: Indexing"), Some(0.75))
        );
        report("indexing", None, None);
        assert_eq!(
            shown(TARKKA_ROOT, cx),
            work(format!("{label}: Loading"), Some(0.5))
        );
        report("loading", None, None);
        assert_eq!(shown(TARKKA_ROOT, cx), None);
    }

    #[gpui::test]
    async fn refreshing_a_worktree_tells_its_servers_files_may_have_changed(
        cx: &mut TestAppContext,
    ) {
        let servers = Arc::new(Controlled::default());
        let projects = cx.new(|_| fixtures::trusting(Arc::default()));
        projects.update(cx, |projects, cx| {
            projects.set_language_servers(servers.clone(), cx)
        });
        let key = FileKey {
            source: Source::Uncommitted,
            path: LANGUAGE_SAMPLE.into(),
        };
        projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key, cx)
            })
            .await
            .unwrap();
        let project = projects.read_with(cx, |projects, _| {
            let found = projects
                .projects
                .iter()
                .find(|project| project.repository.root == Path::new(TARKKA_ROOT));
            found.unwrap().id
        });
        let refresh = |worktree: &str, cx: &mut TestAppContext| {
            projects.update(cx, |projects, cx| {
                projects.refresh(project, worktree.into(), cx)
            });
            cx.run_until_parked();
        };
        let heard = || servers.changes_heard.load(Ordering::Relaxed);

        // A server still starting has nothing to tell.
        refresh(TARKKA_ROOT, cx);
        assert_eq!(heard(), 0);

        servers.gates.lock().unwrap().remove(0).send(()).unwrap();
        cx.run_until_parked();
        refresh(TARKKA_ROOT, cx);
        assert_eq!(heard(), 1);

        // Another worktree's refresh is none of its business.
        refresh("/elsewhere", cx);
        assert_eq!(heard(), 1);
    }

    #[gpui::test]
    async fn a_restarted_server_survives_hearing_the_last_one_stopped(cx: &mut TestAppContext) {
        let servers = Arc::new(Controlled::default());
        let projects = cx.new(|_| fixtures::trusting(Arc::default()));
        projects.update(cx, |projects, cx| {
            projects.set_language_servers(servers.clone(), cx)
        });
        let open = async |path: &str, cx: &mut TestAppContext| {
            let key = FileKey {
                source: Source::Uncommitted,
                path: path.into(),
            };
            projects
                .update(cx, |projects, cx| {
                    projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
                })
                .await
                .unwrap();
            cx.run_until_parked();
            projects.read_with(cx, |projects, _| {
                projects
                    .document(Path::new(TARKKA_ROOT), &key)
                    .unwrap()
                    .clone()
            })
        };
        // Lets the oldest start still waiting finish.
        let release = || servers.gates.lock().unwrap().remove(0).send(()).unwrap();

        let first = open(LANGUAGE_SAMPLE, cx).await;
        release();
        cx.run_until_parked();
        first.read_with(cx, |document, _| {
            assert_eq!(document.language_server(), Some(FAKE_SERVER));
        });

        // It stops, and a file opens before Tarkka hears, which starts another.
        let (running, stop) = servers.stops.lock().unwrap().remove(0);
        running.store(false, Ordering::Release);
        let second = open("crates/components/src/palette/row.rs", cx).await;
        stop.send("It crashed.".into()).unwrap();
        cx.run_until_parked();
        release();
        cx.run_until_parked();
        second.read_with(cx, |document, _| {
            assert_eq!(document.language_server(), Some(FAKE_SERVER));
        });
    }

    /// The fake's servers, noting each start with the options it got.
    #[derive(Debug, Default)]
    struct Recording(Mutex<Vec<(String, ServerOptions)>>);

    impl LanguageServerBackend for Recording {
        fn providers(&self) -> Vec<ServerProvider> {
            FakeLanguageServers.providers()
        }

        fn start(&self, worktree: &Path, provider: &str, options: &ServerOptions) -> Starting {
            let start = (provider.to_owned(), options.clone());
            self.0.lock().unwrap().push(start);
            FakeLanguageServers.start(worktree, provider, options)
        }
    }

    #[gpui::test]
    async fn a_projects_choices_move_its_documents_between_servers(cx: &mut TestAppContext) {
        let servers = Arc::new(Recording::default());
        let projects = cx.new(|_| fixtures::trusting(Arc::default()));
        projects.update(cx, |projects, cx| {
            projects.set_language_servers(servers.clone(), cx)
        });
        let key = FileKey {
            source: Source::Uncommitted,
            path: SYNTAX_SAMPLE.into(),
        };
        projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let document = projects.read_with(cx, |projects, _| {
            let document = projects.document(Path::new(TARKKA_ROOT), &key);
            document.unwrap().clone()
        });
        let server = |cx: &mut TestAppContext| {
            document.read_with(cx, |document, _| {
                document.language_server().map(str::to_owned)
            })
        };
        let [jdtls, java_next] = FAKE_JAVA_SERVERS;
        let indexing = |value: &str| ServerOptions::from([("indexing".into(), value.into())]);
        let choose = |server: Option<&str>, value: &str, cx: &mut TestAppContext| {
            let choices = ServerChoices {
                servers: HashMap::from([("java".into(), server.map(str::to_owned))]),
                options: HashMap::from([(java_next.into(), indexing(value))]),
            };
            projects.update(cx, |projects, cx| {
                projects.set_server_choices([(TARKKA, choices)], cx)
            });
            cx.run_until_parked();
        };
        assert_eq!(server(cx).as_deref(), Some(jdtls));

        choose(None, "light", cx);
        assert_eq!(server(cx), None);
        choose(Some(java_next), "light", cx);
        assert_eq!(server(cx).as_deref(), Some(java_next));
        // New options start it again.
        choose(Some(java_next), "full", cx);
        assert_eq!(server(cx).as_deref(), Some(java_next));
        choose(Some(java_next), "full", cx);

        assert_eq!(
            *servers.0.lock().unwrap(),
            [
                (jdtls.into(), ServerOptions::new()),
                (java_next.into(), indexing("light")),
                (java_next.into(), indexing("full")),
            ]
        );
    }
    #[gpui::test]
    async fn a_start_chosen_away_from_while_starting_leaves_the_one_after_it_alone(
        cx: &mut TestAppContext,
    ) {
        let servers = Arc::new(Controlled::default());
        let projects = cx.new(|_| fixtures::trusting(Arc::default()));
        projects.update(cx, |projects, cx| {
            projects.set_language_servers(servers.clone(), cx)
        });
        let key = FileKey {
            source: Source::Uncommitted,
            path: SYNTAX_SAMPLE.into(),
        };
        projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let document = projects.read_with(cx, |projects, _| {
            let document = projects.document(Path::new(TARKKA_ROOT), &key);
            document.unwrap().clone()
        });
        let [_, java_next] = FAKE_JAVA_SERVERS;
        let choose = |indexing: &str, cx: &mut TestAppContext| {
            let choices = ServerChoices {
                servers: HashMap::from([("java".into(), Some(java_next.into()))]),
                options: HashMap::from([(
                    java_next.into(),
                    ServerOptions::from([("indexing".into(), indexing.into())]),
                )]),
            };
            projects.update(cx, |projects, cx| {
                projects.set_server_choices([(TARKKA, choices)], cx)
            });
            cx.run_until_parked();
        };
        // jdtls, then java-next with light indexing, are both still starting when full indexing
        // is chosen.
        choose("light", cx);
        choose("full", cx);
        let mut gates = std::mem::take(&mut *servers.gates.lock().unwrap());
        assert_eq!(gates.len(), 3);
        let latest = gates.pop().unwrap();
        // The earlier starts were dropped, so nobody waits at their gates.
        for gate in gates {
            gate.send(()).ok();
        }
        cx.run_until_parked();
        document.read_with(cx, |document, _| {
            assert_eq!(document.language_server(), None)
        });

        latest.send(()).unwrap();
        cx.run_until_parked();
        document.read_with(cx, |document, _| {
            assert_eq!(document.language_server(), Some(java_next));
        });
        let notices = cx.update(Notices::global);
        notices.read_with(cx, |notices, _| assert_eq!(notices.held().len(), 0));
    }
}
