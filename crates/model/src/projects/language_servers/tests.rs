use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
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
        async move {
            opened.await.ok();
            let session = starting.await?.session;
            Ok(Started {
                session: Arc::new(Stoppable { session, running }),
                stopped,
            })
        }
        .boxed()
    }
}

struct Stoppable {
    session: Arc<dyn LanguageSession>,
    running: Arc<AtomicBool>,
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
