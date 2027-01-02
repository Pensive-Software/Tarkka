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
    DefinedIn, Definition, FileEvent, FileKey, ItemTone, ItemsSender, ProgressSender,
    PullRequestCommits, SessionFile, SetupProgress, Source, Starting,
    fixtures::{
        self, FAKE_JAVA_SERVERS, FAKE_SERVER, FakeGit, FakeLanguageServers, LANGUAGE_SAMPLE,
        SYNTAX_SAMPLE, TARKKA, TARKKA_ROOT,
    },
    items_channel,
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
    /// Where each start says what it shows in the title bar.
    items: Mutex<Vec<ItemsSender>>,
    /// Each click on an item that any session heard of.
    clicks: Arc<Mutex<Vec<String>>>,
}

impl LanguageServerBackend for Controlled {
    fn providers(&self) -> Vec<ServerProvider> {
        FakeLanguageServers.providers()
    }

    fn checkouts(&self, worktree: &Path) -> Result<PathBuf> {
        FakeLanguageServers.checkouts(worktree)
    }

    fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        let starting = FakeLanguageServers.start(workspace, provider, options, progress.clone());
        let (gate, opened) = oneshot::channel();
        self.gates.lock().unwrap().push(gate);
        let running = Arc::new(AtomicBool::new(true));
        let (stop, stopped) = oneshot::channel();
        self.stops.lock().unwrap().push((running.clone(), stop));
        let changes_heard = self.changes_heard.clone();
        let clicks = self.clicks.clone();
        self.progress.lock().unwrap().push(progress);
        let (show, items) = items_channel();
        self.items.lock().unwrap().push(show);
        async move {
            opened.await.ok();
            let session = starting.await?.session;
            let session = Stoppable {
                session,
                running,
                changes_heard,
                clicks,
            };
            Ok(Started {
                session: Arc::new(session),
                stopped,
                items,
            })
        }
        .boxed()
    }
}

struct Stoppable {
    session: Arc<dyn LanguageSession>,
    running: Arc<AtomicBool>,
    changes_heard: Arc<AtomicUsize>,
    clicks: Arc<Mutex<Vec<String>>>,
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

    fn act_on_item(&self, item: &str, action: &str) {
        self.clicks.lock().unwrap().push(format!("{item} {action}"));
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
async fn a_servers_items_show_in_its_worktree_until_it_removes_them_or_stops(
    cx: &mut TestAppContext,
) {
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
        let opened = projects.update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key, cx)
        });
        opened.await.document().unwrap();
        // Its server's start has begun.
        cx.run_until_parked();
    };
    // Each server with items in the worktree, with their labels.
    let shown = |worktree: &str, cx: &mut TestAppContext| -> Vec<(String, Vec<String>)> {
        cx.executor().advance_clock(ITEMS_APART);
        cx.run_until_parked();
        let shown = projects.read_with(cx, |projects, _| {
            projects.language_server_items(Path::new(worktree))
        });
        let labels = |items: Vec<ServerItem>| items.into_iter().map(|item| item.label).collect();
        (shown.into_iter())
            .map(|shown| (shown.server, labels(shown.items)))
            .collect()
    };
    let set = |start: usize, labels: &[&str]| {
        let item = |label: &&str| ServerItem {
            id: (*label).into(),
            label: (*label).into(),
            icon: None,
            tone: ItemTone::Warning,
            description: None,
            actions: Vec::new(),
        };
        let items = labels.iter().map(item).collect();
        servers.items.lock().unwrap()[start].send(items);
    };
    let on = |server: &str, labels: &[&str]| {
        let labels = labels.iter().map(|label| (*label).to_owned()).collect();
        (server.to_owned(), labels)
    };
    let release = || servers.gates.lock().unwrap().remove(0).send(()).unwrap();

    // Items set while it starts show once it runs.
    open(LANGUAGE_SAMPLE, cx).await;
    set(0, &["No JDK", "Build failed"]);
    assert_eq!(shown(TARKKA_ROOT, cx), []);
    release();
    let rust = "rust-analyzer";
    assert_eq!(
        shown(TARKKA_ROOT, cx),
        [on(rust, &["No JDK", "Build failed"])]
    );
    assert_eq!(shown("/elsewhere", cx), []);

    set(0, &["Build failed"]);
    assert_eq!(shown(TARKKA_ROOT, cx), [on(rust, &["Build failed"])]);
    open(SYNTAX_SAMPLE, cx).await;
    release();
    cx.run_until_parked();
    set(1, &["JDK 21"]);
    let both = [on("jdtls", &["JDK 21"]), on(rust, &["Build failed"])];
    assert_eq!(shown(TARKKA_ROOT, cx), both);

    set(1, &[]);
    assert_eq!(shown(TARKKA_ROOT, cx), [on(rust, &["Build failed"])]);
    let click = |worktree: &str, cx: &mut TestAppContext| {
        projects.read_with(cx, |projects, _| {
            let worktree = Path::new(worktree);
            let server = ServerItems {
                provider: FAKE_SERVER.into(),
                commit: None,
                server: rust.into(),
                items: Vec::new(),
            };
            projects.act_on_language_server_item(worktree, &server, "Build failed", "retry")
        });
        std::mem::take(&mut *servers.clicks.lock().unwrap())
    };
    assert_eq!(click(TARKKA_ROOT, cx), ["Build failed retry"]);
    assert!(click("/elsewhere", cx).is_empty());
    let (_, stop) = servers.stops.lock().unwrap().remove(0);
    stop.send("It crashed.".into()).unwrap();
    assert_eq!(shown(TARKKA_ROOT, cx), []);
    assert!(click(TARKKA_ROOT, cx).is_empty());
    // It may have set some just before it stopped.
    set(0, &["Build failed"]);
    assert_eq!(shown(TARKKA_ROOT, cx), []);
}

#[gpui::test]
async fn items_a_server_keeps_changing_are_drawn_only_so_often(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    let item = |label: String| ServerItem {
        id: "build".into(),
        label,
        icon: None,
        tone: ItemTone::Warning,
        description: None,
        actions: Vec::new(),
    };
    let (mut show, items) = items_channel();
    let key = SessionKey::of_worktree(Path::new(TARKKA_ROOT), FAKE_SERVER);
    projects.update(cx, |projects, cx| {
        let worktree = Path::new(TARKKA_ROOT);
        projects.show_language_server_items(worktree, FAKE_SERVER, Vec::new(), cx);
        Projects::show_items_from(items, key, 0, cx);
    });
    let drawn = Arc::new(AtomicUsize::new(0));
    let _drawing = cx.update(|cx| {
        let drawn = drawn.clone();
        cx.observe(&projects, move |_, _| {
            drawn.fetch_add(1, Ordering::Relaxed);
        })
    });
    let mut change = |from: usize| {
        for change in from..from + 100 {
            show.send(vec![item(format!("Change {change}"))]);
        }
    };
    let label = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        let shown = projects.read_with(cx, |projects, _| {
            projects.language_server_items(Path::new(TARKKA_ROOT))
        });
        shown[0].items[0].label.clone()
    };
    change(0);
    assert_eq!(label(cx), "Change 99");
    assert_eq!(drawn.load(Ordering::Relaxed), 1);
    change(100);
    assert_eq!(label(cx), "Change 99");
    cx.executor().advance_clock(ITEMS_APART);
    assert_eq!(label(cx), "Change 199");
    assert_eq!(drawn.load(Ordering::Relaxed), 2);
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

/// Where [`Recording`] has pull requests' files put.
const CHECKOUTS: &str = "/checkouts";

/// The fake's servers, noting each start with the options it got, and where it ran.
#[derive(Debug, Default)]
struct Recording(Mutex<Vec<(String, ServerOptions)>>, Mutex<Vec<Ran>>);

/// The folder a server was started for, the worktree that was opened from, if any, and whether it
/// has a sandbox.
type Ran = (PathBuf, Option<PathBuf>, bool);

impl LanguageServerBackend for Recording {
    fn providers(&self) -> Vec<ServerProvider> {
        FakeLanguageServers.providers()
    }

    fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        let start = (provider.to_owned(), options.clone());
        self.0.lock().unwrap().push(start);
        let ran = (
            workspace.folder.to_path_buf(),
            workspace.opened_from.map(Path::to_path_buf),
            workspace.sandboxed,
        );
        self.1.lock().unwrap().push(ran);
        FakeLanguageServers.start(workspace, provider, options, progress)
    }

    fn checkouts(&self, _worktree: &Path) -> Result<PathBuf> {
        Ok(CHECKOUTS.into())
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

/// Projects with the sample pull request, and its Rust files opened, each to be analyzed.
async fn with_pull_request(
    servers: &Arc<impl LanguageServerBackend + 'static>,
    git: &Arc<FakeGit>,
    cx: &mut TestAppContext,
) -> (Entity<Projects>, Vec<Entity<Document>>) {
    let root = Path::new(TARKKA_ROOT);
    let (full, repository) = cx.update(|cx| fixtures::reading::everyday_pull_request(git, cx));
    let commits = PullRequestCommits::new(&repository, &full.pull);
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(servers.clone(), cx)
    });
    let compared = projects.update(cx, |projects, cx| projects.compare(root, commits, cx));
    let compared = compared.await.unwrap();
    let paths = compared.files.iter().map(|file| file.path.clone());
    let rust = paths.filter(|path| path.extension().is_some_and(|it| it == "rs"));
    let opening = projects.update(cx, |projects, cx| {
        projects.open_files(root, &compared.source, rust, cx)
    });
    let mut documents = Vec::new();
    for opening in opening {
        let document = opening.await.document().unwrap().clone();
        projects.update(cx, |projects, cx| projects.analyze(root, &document, cx));
        documents.push(document);
    }
    cx.run_until_parked();
    (projects, documents)
}

#[gpui::test]
async fn a_pull_requests_files_have_a_sandboxed_server_until_none_is_open(cx: &mut TestAppContext) {
    let (servers, git) = (Arc::new(Recording::default()), Arc::new(FakeGit::default()));
    let (projects, mut documents) = with_pull_request(&servers, &git, cx).await;
    let analyzed = |documents: &[Entity<Document>], cx: &mut TestAppContext| {
        (documents.iter())
            .filter(|document| {
                document.read_with(cx, |it, _| it.language_server() == Some(FAKE_SERVER))
            })
            .count()
    };
    let started = || std::mem::take(&mut *servers.1.lock().unwrap());
    let checkout = Path::new(CHECKOUTS).join("0");
    let of_pull_request = |sandboxed| (checkout.clone(), Some(TARKKA_ROOT.into()), sandboxed);
    assert!(documents.len() > 1);
    // All but those it deletes.
    assert!(analyzed(&documents, cx) > 1);
    // One for all of them.
    assert_eq!(started(), [of_pull_request(true)]);
    assert!(git.holds_files_apart());

    // The worktree's own file has another, without a sandbox.
    let key = FileKey {
        source: Source::Uncommitted,
        path: LANGUAGE_SAMPLE.into(),
    };
    let opening = projects.update(cx, |projects, cx| {
        projects.open_document(TARKKA_ROOT.into(), key, cx)
    });
    let own = opening.await;
    cx.run_until_parked();
    assert_eq!(started(), [(TARKKA_ROOT.into(), None, false)]);

    // Trusting who opens them starts the pull request's alone again.
    let trust = ServerChoices {
        trusts_pull_requests: true,
        ..ServerChoices::default()
    };
    projects.update(cx, |projects, cx| {
        projects.set_server_choices([(TARKKA, trust)], cx)
    });
    cx.run_until_parked();
    assert_eq!(started(), [of_pull_request(false)]);
    assert!(analyzed(&documents, cx) > 1);

    let last = documents.pop().unwrap();
    cx.update(|_| documents.clear());
    assert!(git.holds_files_apart());
    cx.update(|_| drop(last));
    assert!(!git.holds_files_apart());
    let own = own.document().unwrap();
    own.read_with(cx, |it, _| {
        assert_eq!(it.language_server(), Some(FAKE_SERVER))
    });
    assert_eq!(started(), []);
}

#[gpui::test]
async fn what_a_pull_requests_server_shows_says_so_and_a_click_reaches_it(cx: &mut TestAppContext) {
    let (servers, git) = (
        Arc::new(Controlled::default()),
        Arc::new(FakeGit::default()),
    );
    let (projects, _documents) = with_pull_request(&servers, &git, cx).await;
    servers.gates.lock().unwrap().remove(0).send(()).unwrap();
    cx.run_until_parked();
    servers.items.lock().unwrap()[0].send(vec![ServerItem {
        id: "status".into(),
        label: "Workspace not loaded".into(),
        icon: None,
        tone: ItemTone::Error,
        description: None,
        actions: Vec::new(),
    }]);
    cx.run_until_parked();
    projects.read_with(cx, |projects, _| {
        let root = Path::new(TARKKA_ROOT);
        let shown = projects.language_server_items(root);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].server, "rust-analyzer (pull request)");
        projects.act_on_language_server_item(root, &shown[0], "status", "reload");
    });
    assert_eq!(*servers.clicks.lock().unwrap(), ["status reload"]);
}

#[gpui::test]
async fn what_a_pull_requests_file_uses_is_defined_in_the_pull_request(cx: &mut TestAppContext) {
    let (servers, git) = (Arc::new(Recording::default()), Arc::new(FakeGit::default()));
    let (_projects, documents) = with_pull_request(&servers, &git, cx).await;
    let declares = |document: &Document| {
        let text = document.snapshot().rope().to_string();
        let name = text.find("fn ")? + "fn ".len();
        document.language_server().map(|_| name)
    };
    let (document, name) = (documents.iter())
        .find_map(|it| Some((it, it.read_with(cx, |it, _| declares(it))?)))
        .expect("one declares a function");
    let (key, offset) = document
        .update(cx, |it, cx| it.definition(name, cx))
        .await
        .expect("it's where it's declared");
    assert_eq!(offset, name);
    document.read_with(cx, |it, _| assert_eq!(*it.key(), key));
}

#[gpui::test]
async fn a_file_a_pull_requests_server_supplies_keeps_that_server(cx: &mut TestAppContext) {
    let (servers, git) = (Arc::new(Recording::default()), Arc::new(FakeGit::default()));
    let (projects, documents) = with_pull_request(&servers, &git, cx).await;
    let started = || std::mem::take(&mut *servers.1.lock().unwrap()).len();
    assert_eq!(started(), 1);
    let asked = documents[0].read_with(cx, |it, _| it.key().source.clone());
    let definition = Definition {
        file: DefinedIn::Supplied(fixtures::supplied_object()),
        offset: 0,
    };
    let key = definition.key(FAKE_SERVER.into(), &asked);
    let opening = projects.update(cx, |projects, cx| {
        projects.open_document(TARKKA_ROOT.into(), key, cx)
    });
    let library = opening.await.document().unwrap().clone();
    cx.update(|_| drop(documents));
    library.read_with(cx, |it, _| {
        assert_eq!(it.language_server(), Some(FAKE_SERVER));
        // What it uses can be in the pull request again.
        let back = Definition::at("lib.rs", 0).key(FAKE_SERVER.into(), &it.key().source);
        assert_eq!(back.source, asked);
    });
    assert_eq!(started(), 0, "the worktree's was asked for it");
    let running = |cx: &mut TestAppContext| {
        projects.read_with(cx, |it, _| {
            it.language_servers.as_ref().unwrap().sessions.len()
        })
    };
    assert_eq!(running(cx), 1);
    cx.update(|_| drop(library));
    assert_eq!(running(cx), 0);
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
