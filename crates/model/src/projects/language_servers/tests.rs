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
use crate::OptionValue;
use crate::{
    FileEvent, FileKey, ProgressSender, SessionFile, SetupProgress, Source, Starting,
    fixtures::{
        self, FAKE_JAVA_SERVERS, FAKE_SERVER, FakeLanguageServers, LANGUAGE_SAMPLE, SYNTAX_SAMPLE,
        TARKKA, TARKKA_ROOT,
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
    /// Where each start's work goes.
    progress: Mutex<Vec<ProgressSender>>,
}

impl LanguageServerBackend for Controlled {
    fn providers(&self) -> Vec<ServerProvider> {
        FakeLanguageServers.providers()
    }

    fn start(
        &self,
        worktree: &Path,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        let starting = FakeLanguageServers.start(worktree, provider, options, progress.clone());
        let (gate, opened) = oneshot::channel();
        self.gates.lock().unwrap().push(gate);
        let running = Arc::new(AtomicBool::new(true));
        let (stop, stopped) = oneshot::channel();
        self.stops.lock().unwrap().push((running.clone(), stop));
        let changes_heard = self.changes_heard.clone();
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
async fn a_worktree_shows_its_server_starting_then_the_work_it_began_last(cx: &mut TestAppContext) {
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
        .document()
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

    // Work it does as it starts, such as setting up its sandbox, shows in its place.
    let setup = SetupProgress::new(&servers.progress.lock().unwrap()[0]);
    setup.report(None);
    assert_eq!(
        shown(TARKKA_ROOT, cx),
        work(format!("{label}: {}", SetupProgress::TITLE), None)
    );
    setup.report(Some(0.5));
    assert_eq!(
        shown(TARKKA_ROOT, cx),
        work(format!("{label}: {}", SetupProgress::TITLE), Some(0.5))
    );
    drop(setup);
    assert_eq!(
        shown(TARKKA_ROOT, cx),
        work(format!("Starting {label}"), None)
    );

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
async fn refreshing_a_worktree_tells_its_servers_files_may_have_changed(cx: &mut TestAppContext) {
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
        .document()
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
        let document = projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
            })
            .await
            .document()
            .unwrap()
            .clone();
        cx.run_until_parked();
        document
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

    fn start(
        &self,
        worktree: &Path,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        let start = (provider.to_owned(), options.clone());
        self.0.lock().unwrap().push(start);
        FakeLanguageServers.start(worktree, provider, options, progress)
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
    let document = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    cx.run_until_parked();
    let server = |cx: &mut TestAppContext| {
        document.read_with(cx, |document, _| {
            document.language_server().map(str::to_owned)
        })
    };
    let [jdtls, java_next] = FAKE_JAVA_SERVERS;
    let indexing =
        |value: &str| ServerOptions::from([("indexing".into(), OptionValue::Text(value.into()))]);
    let choose = |server: Option<&str>, value: &str, cx: &mut TestAppContext| {
        let choices = ServerChoices {
            servers: HashMap::from([("java".into(), server.map(str::to_owned))]),
            options: HashMap::from([(java_next.into(), indexing(value))]),
            ..ServerChoices::default()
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
    let document = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    cx.run_until_parked();
    let [_, java_next] = FAKE_JAVA_SERVERS;
    let choose = |indexing: &str, cx: &mut TestAppContext| {
        let choices = ServerChoices {
            servers: HashMap::from([("java".into(), Some(java_next.into()))]),
            options: HashMap::from([(
                java_next.into(),
                ServerOptions::from([("indexing".into(), OptionValue::Text(indexing.into()))]),
            )]),
            ..ServerChoices::default()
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

/// Servers a test adds, replaces and removes while Tarkka runs.
#[gpui::test]
async fn servers_come_and_go_while_a_file_is_open(cx: &mut TestAppContext) {
    let servers = Arc::new(Recording::default());
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(servers.clone(), cx)
    });
    let key = FileKey {
        source: Source::Uncommitted,
        path: SYNTAX_SAMPLE.into(),
    };
    let document = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key, cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    cx.run_until_parked();
    let [jdtls, java_next] = FAKE_JAVA_SERVERS;
    let mut refresh = |providers: &[ServerProvider], off: &[&str]| {
        let choices = ServerChoices {
            off: off.iter().map(|id| id.to_string()).collect(),
            ..ServerChoices::default()
        };
        projects.update(cx, |projects, cx| {
            projects.refresh_language_servers(providers.to_vec(), [(TARKKA, choices)], cx)
        });
        cx.run_until_parked();
        let server = document.read_with(cx, |document, _| {
            document.language_server().map(str::to_owned)
        });
        let started = std::mem::take(&mut *servers.0.lock().unwrap());
        let started: Vec<_> = started.into_iter().map(|(id, _)| id).collect();
        (server, started)
    };
    let all = servers_offered();
    let without = |id: &str| -> Vec<_> {
        let kept = all.iter().filter(|provider| provider.id != id);
        kept.cloned().collect()
    };
    let is = |id: &str| Some(id.to_owned());
    assert_eq!(refresh(&all, &[]), (is(jdtls), vec![jdtls.to_owned()]));
    // Nothing changed, so it goes on running.
    assert_eq!(refresh(&all, &[]), (is(jdtls), vec![]));

    let mut replaced = all.clone();
    for provider in &mut replaced {
        provider.revision = "2".into();
    }
    assert_eq!(refresh(&replaced, &[]), (is(jdtls), vec![jdtls.to_owned()]));

    // Another plugin's server takes over from one that's off, and from one that's gone.
    let taken_over = (is(java_next), vec![java_next.to_owned()]);
    assert_eq!(refresh(&replaced, &[jdtls]), taken_over);
    assert_eq!(refresh(&all, &[]), (is(jdtls), vec![jdtls.to_owned()]));
    assert_eq!(refresh(&without(jdtls), &[]), taken_over);

    let neither: Vec<_> = without(jdtls)
        .into_iter()
        .filter(|provider| provider.id != java_next)
        .collect();
    assert_eq!(refresh(&neither, &[]), (None, vec![]));
    assert_eq!(refresh(&all, &[jdtls, java_next]), (None, vec![]));
}

fn servers_offered() -> Vec<ServerProvider> {
    FakeLanguageServers.providers()
}
