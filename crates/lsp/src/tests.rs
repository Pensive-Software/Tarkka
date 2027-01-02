//! Sessions against servers in this process, which speak the protocol over pipes.

use std::{
    collections::HashMap,
    io::{BufReader, PipeReader, PipeWriter},
    path::{Path, PathBuf},
};

use anyhow::bail;
use futures::{
    StreamExt,
    channel::mpsc::{self, TryRecvError},
    executor::block_on,
};
use model::{
    DefinedIn, Definition, FileEvent, ItemTone, LanguageGroup, LanguageServerBackend,
    LanguageSession, ProgressSender, ProgressUpdate, ServerOptions, ServerProgress, ServerProvider,
    SessionFile, Started, TokenRole, fixtures::contract,
};
use serde_json::{Value, json};
use text::{Rope, SourceId, SourceStamp, TextSnapshot};

use super::*;

struct Peer {
    reader: BufReader<PipeReader>,
    writer: PipeWriter,
}

impl Peer {
    fn receive(&mut self) -> Value {
        wire::read_message(&mut self.reader).unwrap()
    }

    fn expect(&mut self, method: &str) -> Value {
        loop {
            let message = self.receive();
            if message["method"] == method {
                return message;
            }
        }
    }

    fn answer(&mut self, id: Value) -> Value {
        loop {
            let message = self.receive();
            if message["id"] == id && message.get("method").is_none() {
                return message;
            }
        }
    }

    fn send(&mut self, message: Value) {
        wire::write_message(&mut self.writer, &message).unwrap();
    }

    fn initialize(&mut self, capabilities: Value) -> Value {
        let initialize = self.expect("initialize");
        self.send(json!({"jsonrpc": "2.0", "id": initialize["id"], "result": {"capabilities": capabilities}}));
        self.expect("initialized");
        initialize
    }
}

const ROOT: &str = "file:///C:/Projects/my%20app";

fn connect() -> (Started, Peer) {
    connect_at(ROOT)
}

fn connect_at(root: &str) -> (Started, Peer) {
    let (started, peer, _) = connect_reporting(root);
    (started, peer)
}

/// [`connect_at`], with where the session's work goes.
fn connect_reporting(root: &str) -> (Started, Peer, mpsc::UnboundedReceiver<ProgressUpdate>) {
    let (client_reader, server_writer) = std::io::pipe().unwrap();
    let (server_reader, client_writer) = std::io::pipe().unwrap();
    let (progress, updates) = mpsc::unbounded();
    let started = Session::start(
        "test",
        root.into(),
        BufReader::new(client_reader),
        client_writer,
        Server::default(),
        progress,
    )
    .unwrap();
    let peer = Peer {
        reader: BufReader::new(server_reader),
        writer: server_writer,
    };
    (started, peer, updates)
}

fn sandboxed(folder: &Path) -> Workspace<'_> {
    Workspace {
        folder,
        opened_from: None,
        sandboxed: true,
    }
}

/// Where a server's work goes, when the test doesn't look at it.
fn progress() -> ProgressSender {
    mpsc::unbounded().0
}

fn snapshot(source: &SourceId, revision: usize, text: &str) -> TextSnapshot {
    TextSnapshot::new(
        SourceStamp {
            source: source.clone(),
            revision,
        },
        &Rope::from_str(text),
    )
}

fn open(
    session: &dyn LanguageSession,
    text: &TextSnapshot,
) -> (
    Box<dyn SessionFile>,
    futures::channel::mpsc::UnboundedReceiver<FileEvent>,
) {
    session
        .open(Path::new("src/main.rs"), "rust", text.clone())
        .unwrap()
}

#[test]
fn work_the_server_reports_reaches_the_session_with_its_title_and_fraction() {
    let (
        Started {
            session: _session, ..
        },
        mut peer,
        mut progress,
    ) = connect_reporting(ROOT);
    peer.initialize(json!({}));
    let send = |peer: &mut Peer, token: Value, value: Value| {
        peer.send(json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": token, "value": value}}));
    };
    send(
        &mut peer,
        json!("rustAnalyzer/Indexing"),
        json!({"kind": "begin", "title": "Indexing", "percentage": 0}),
    );
    send(
        &mut peer,
        json!("rustAnalyzer/Indexing"),
        json!({"kind": "report", "message": "3/4 (core)", "percentage": 75}),
    );
    // Work it never said began is left out.
    send(
        &mut peer,
        json!(7),
        json!({"kind": "report", "message": "lost"}),
    );
    send(
        &mut peer,
        json!("rustAnalyzer/Indexing"),
        json!({"kind": "end"}),
    );

    let updates: Vec<_> = block_on(progress.by_ref().take(3).collect());
    let id = "rustAnalyzer/Indexing".to_owned();
    assert_eq!(
        updates,
        [
            ProgressUpdate {
                id: id.clone(),
                progress: Some(ServerProgress {
                    title: "Indexing".into(),
                    message: None,
                    fraction: Some(0.),
                }),
            },
            ProgressUpdate {
                id: id.clone(),
                progress: Some(ServerProgress {
                    title: "Indexing".into(),
                    message: Some("3/4 (core)".into()),
                    fraction: Some(0.75),
                }),
            },
            ProgressUpdate { id, progress: None },
        ]
    );
}

#[test]
fn a_folder_is_removed_once_what_it_is_for_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let targets = folder.path().join("targets");
    let kept = folder.path().join("kept");
    std::fs::create_dir(&kept).unwrap();
    for (target, worktree) in [
        ("of-kept", Some(kept.clone())),
        ("of-gone", Some(folder.path().join("gone"))),
        ("unnamed", None),
    ] {
        std::fs::create_dir_all(targets.join(target).join("debug")).unwrap();
        if let Some(worktree) = worktree {
            let record = targets.join(format!("{target}.{}", sandbox::folders::RECORD));
            std::fs::write(record, worktree.to_str().unwrap()).unwrap();
        }
    }
    std::fs::write(targets.join("of-gone.lock"), "staged").unwrap();
    // As earlier versions recorded it, in the folder.
    let old = targets.join("old-gone");
    std::fs::create_dir_all(&old).unwrap();
    let gone = folder.path().join("gone too");
    std::fs::write(old.join("worktree"), gone.to_str().unwrap()).unwrap();
    sandbox::folders::prune(&targets);
    let mut left: Vec<_> = std::fs::read_dir(&targets)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["of-kept", "of-kept.of", "unnamed"]);
}

/// On Linux and macOS every path has the same root, so a drive's being away can't be told from
/// a folder's being removed.
#[cfg(windows)]
#[test]
fn a_folder_is_kept_while_the_drive_it_is_for_is_not_there() {
    let folder = tempfile::tempdir().unwrap();
    let targets = folder.path().join("targets");
    std::fs::create_dir_all(targets.join("away")).unwrap();
    // A drive letter no drive has, as if it were unplugged.
    let letter = ('D'..='Z')
        .rev()
        .find(|letter| !Path::new(&format!("{letter}:\\")).exists())
        .unwrap();
    let record = targets.join(format!("away.{}", sandbox::folders::RECORD));
    std::fs::write(&record, format!("{letter}:\\worktree")).unwrap();
    sandbox::folders::prune(&targets);
    assert!(targets.join("away").exists());
}

/// Each worktree had a target folder of its own when every server was sandboxed, which can hold
/// gigabytes.
#[test]
fn a_server_for_a_worktree_has_no_sandbox_and_removes_the_folders_it_had_for_one() {
    use sandbox::folders::record;

    let folder = tempfile::tempdir().unwrap();
    let (worktree, other) = (folder.path().join("worktree"), folder.path().join("other"));
    for made in [&worktree, &other] {
        std::fs::create_dir_all(made.join(".git")).unwrap();
    }
    let kind = servers::ServerKind::RustAnalyzer;
    let own = cache::sandbox(folder.path()).join(kind.program());
    let of = |worktree: &Path| {
        [
            record(&own.join("targets"), worktree).unwrap(),
            record(&own.join("repositories"), &repository(worktree)).unwrap(),
        ]
    };
    let (unused, kept) = (of(&worktree), of(&other));
    let command = kind.command(folder.path().join("installed"), "rust-analyzer");
    let workspace = Workspace {
        folder: &worktree,
        opened_from: None,
        sandboxed: false,
    };
    let launch = policy::launch(kind, workspace, &command, folder.path(), Vec::new()).unwrap();
    assert!(launch.lockfile.is_none());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while unused.iter().any(|folder| folder.exists()) {
        assert!(std::time::Instant::now() < deadline, "they're still there");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(kept.iter().all(|folder| folder.exists()));
}

#[test]
fn a_repositorys_checkouts_are_kept_until_it_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let backend = LanguageServers::new(Some(folder.path().join("cache")));
    let repository = |name: &str| {
        let worktree = folder.path().join(name);
        std::fs::create_dir_all(worktree.join(".git")).unwrap();
        worktree
    };
    let (first, second) = (repository("first"), repository("second"));
    let of_first = backend.checkouts(&first).unwrap();
    assert_eq!(backend.checkouts(&first).unwrap(), of_first);
    let of_second = backend.checkouts(&second).unwrap();
    assert_ne!(of_first, of_second);
    std::fs::remove_dir_all(&first).unwrap();
    backend.checkouts(&second).unwrap();
    assert!(!of_first.exists() && of_second.exists());
}

#[test]
fn a_server_whose_problems_are_not_worth_showing_is_asked_for_none() {
    let (client_reader, server_writer) = std::io::pipe().unwrap();
    let (server_reader, client_writer) = std::io::pipe().unwrap();
    let Started { session, .. } = Session::start(
        "test",
        ROOT.into(),
        BufReader::new(client_reader),
        client_writer,
        Server {
            hides_problems: true,
            ..Server::default()
        },
        progress(),
    )
    .unwrap();
    let mut peer = Peer {
        reader: BufReader::new(server_reader),
        writer: server_writer,
    };
    let (file, mut events) = open(
        session.as_ref(),
        &snapshot(&SourceId::default(), 0, "fn main() {}"),
    );
    peer.initialize(json!({"diagnosticProvider": {}, "hoverProvider": true}));
    let uri = peer.expect("textDocument/didOpen")["params"]["textDocument"]["uri"].clone();
    peer.send(
        json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {
            "uri": uri,
            "diagnostics": [{
                "range": {
                    "start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}
                },
                "message": "wrong"
            }]
        }}),
    );
    let hover = file.hover(3);
    // The next thing it's asked.
    let asked = peer.receive();
    assert_eq!(asked["method"], "textDocument/hover");
    peer.send(json!({"jsonrpc": "2.0", "id": asked["id"], "result": null}));
    block_on(hover).unwrap();
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_changed_lockfile_is_copied_and_its_workspace_loaded_again() {
    let folder = tempfile::tempdir().unwrap();
    let worktree = folder.path().join("worktree");
    std::fs::create_dir(&worktree).unwrap();
    std::fs::write(worktree.join("Cargo.lock"), "first").unwrap();
    let copy = folder.path().join("target").join("Cargo.lock");
    let staging = folder.path().join("target.lock");
    let lockfile = policy::Lockfile::new(&worktree, copy.clone(), staging).unwrap();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "first");
    let (client_reader, server_writer) = std::io::pipe().unwrap();
    let (server_reader, client_writer) = std::io::pipe().unwrap();
    let Started { session, .. } = Session::start(
        "test",
        ROOT.into(),
        BufReader::new(client_reader),
        client_writer,
        Server {
            lockfile: Some(lockfile),
            ..Server::default()
        },
        progress(),
    )
    .unwrap();
    let mut peer = Peer {
        reader: BufReader::new(server_reader),
        writer: server_writer,
    };
    peer.initialize(json!({}));

    // Neither another file nor the same lockfile asks for anything.
    session.files_changed(Some(&[PathBuf::from("src/main.rs")]));
    session.files_changed(None);
    std::fs::write(worktree.join("Cargo.lock"), "second").unwrap();
    session.files_changed(Some(&[PathBuf::from("Cargo.lock")]));
    reloaded_with(&mut peer, &copy, "second");

    // As a pull does, without the window coming back to the front.
    std::fs::write(worktree.join("Cargo.lock"), "third").unwrap();
    reloaded_with(&mut peer, &copy, "third");
}

/// Waits for the server to be asked to load its workspace again with `copy` holding `locked`.
fn reloaded_with(peer: &mut Peer, copy: &Path, locked: &str) {
    for _ in 0..10 {
        assert_eq!(peer.receive()["method"], "rust-analyzer/reloadWorkspace");
        // The copy is written before the server's asked, though an ask from before may come
        // first.
        if std::fs::read_to_string(copy).unwrap() == locked {
            return;
        }
    }
    panic!("the copy never held {locked}");
}

#[cfg(unix)]
#[test]
fn a_lockfile_copy_never_follows_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let worktree = folder.path().join("worktree");
    std::fs::create_dir(&worktree).unwrap();
    let secret = folder.path().join("id_ed25519");
    std::fs::write(&secret, "secret").unwrap();
    // A pull request's lockfile that leads to a key of the user's isn't copied where a sandbox
    // reads it.
    std::os::unix::fs::symlink(&secret, worktree.join("Cargo.lock")).unwrap();
    let target = folder.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let copy = target.join("Cargo.lock");
    // Nor does Tarkka write through a link a sandbox put where the copy goes.
    let bashrc = folder.path().join(".bashrc");
    std::fs::write(&bashrc, "the user's").unwrap();
    std::os::unix::fs::symlink(&bashrc, &copy).unwrap();
    let lockfile =
        policy::Lockfile::new(&worktree, copy.clone(), folder.path().join("target.lock")).unwrap();
    assert!(std::fs::symlink_metadata(&copy).unwrap().is_symlink());

    std::fs::remove_file(worktree.join("Cargo.lock")).unwrap();
    std::fs::write(worktree.join("Cargo.lock"), "locked").unwrap();
    assert!(lockfile.refresh().unwrap());
    assert!(std::fs::symlink_metadata(&copy).unwrap().is_file());
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "locked");
    assert_eq!(std::fs::read_to_string(&bashrc).unwrap(), "the user's");
}

#[test]
fn what_is_sent_before_the_server_initializes_waits_in_order() {
    let (Started { session, .. }, mut peer) = connect();
    let source = SourceId::default();
    let (mut file, _events) = open(session.as_ref(), &snapshot(&source, 0, "fn main() {}"));
    file.change(snapshot(&source, 1, "fn main() { todo!() }"))
        .unwrap();
    let hover = file.hover(3);
    let initialize = peer.initialize(json!({"hoverProvider": true}));
    let params = &initialize["params"];
    assert_eq!(params["rootUri"], ROOT);
    assert_eq!(params["workspaceFolders"][0]["name"], "my app");
    assert_eq!(params["processId"], std::process::id());
    assert_eq!(
        params["capabilities"]["general"]["positionEncodings"],
        json!(["utf-16"])
    );

    let opened = peer.receive();
    assert_eq!(opened["method"], "textDocument/didOpen");
    assert_eq!(
        opened["params"]["textDocument"]["uri"],
        format!("{ROOT}/src/main.rs")
    );
    assert_eq!(opened["params"]["textDocument"]["version"], 0);
    let changed = peer.receive();
    assert_eq!(changed["method"], "textDocument/didChange");
    assert_eq!(changed["params"]["textDocument"]["version"], 1);
    assert_eq!(
        changed["params"]["contentChanges"][0]["text"],
        "fn main() { todo!() }"
    );
    // The server doesn't pull diagnostics, so those requests never went.
    let request = peer.receive();
    assert_eq!(request["method"], "textDocument/hover");
    assert_eq!(
        request["params"]["position"],
        json!({"line": 0, "character": 3})
    );
    peer.send(json!({"jsonrpc": "2.0", "id": request["id"], "result": {"contents": "main"}}));
    let hover = block_on(hover).unwrap();
    assert_eq!(hover.stamp.revision, 1);
    assert_eq!(hover.value.unwrap().markdown, "main");
    // No inlay hints or tokens, so those are answered without asking.
    assert!(block_on(file.inlay_hints(0..4)).is_err());
    assert!(block_on(file.semantic_tokens(0..4)).is_err());
}

const TOKENS_TEXT: &str = "let a = 1;\n🦀 let b = a;\n";

/// `b` and its value `a`, on the second line of [`TOKENS_TEXT`], counted from the line before.
const SECOND_LINE_TOKENS: [u64; 10] = [1, 7, 1, 0, 1, 0, 4, 1, 0, 0];

fn legend() -> Value {
    json!({"tokenTypes": ["variable"], "tokenModifiers": ["declaration"]})
}

fn token_words(text: &str, spans: &[model::TokenSpan]) -> Vec<(String, TokenRole)> {
    spans
        .iter()
        .map(|span| (text[span.bytes()].to_owned(), span.role()))
        .collect()
}

#[test]
fn a_server_that_only_colors_whole_files_is_asked_for_one_and_read_for_the_lines_asked_for() {
    let (Started { session, .. }, mut peer) = connect();
    let source = SourceId::default();
    let (file, _events) = open(session.as_ref(), &snapshot(&source, 0, TOKENS_TEXT));
    let second_line = TOKENS_TEXT.find('🦀').unwrap();
    // Asked before the server says what it offers.
    let reply = file.semantic_tokens(second_line..second_line);
    peer.initialize(json!({"semanticTokensProvider": {"legend": legend(), "full": true}}));
    let request = peer.expect("textDocument/semanticTokens/full");
    assert_eq!(request["params"].get("range"), None);
    let mut data = vec![0, 4, 1, 0, 1];
    data.extend(SECOND_LINE_TOKENS);
    peer.send(json!({"jsonrpc": "2.0", "id": request["id"], "result": {"data": data}}));
    let tokens = block_on(reply).unwrap().value;
    assert_eq!(
        token_words(TOKENS_TEXT, &tokens),
        [
            ("b".into(), TokenRole::Variable),
            ("a".into(), TokenRole::Variable)
        ]
    );
}

#[test]
fn a_server_that_colors_ranges_is_asked_for_the_range() {
    let (Started { session, .. }, mut peer) = connect();
    peer.initialize(
        json!({"semanticTokensProvider": {"legend": legend(), "range": true, "full": true}}),
    );
    let source = SourceId::default();
    let (file, _events) = open(session.as_ref(), &snapshot(&source, 0, TOKENS_TEXT));
    let second_line = TOKENS_TEXT.find('🦀').unwrap();
    let reply = file.semantic_tokens(second_line..TOKENS_TEXT.len());
    let request = peer.expect("textDocument/semanticTokens/range");
    assert_eq!(
        request["params"]["range"],
        json!({"start": {"line": 1, "character": 0}, "end": {"line": 2, "character": 0}})
    );
    peer.send(
        json!({"jsonrpc": "2.0", "id": request["id"], "result": {"data": SECOND_LINE_TOKENS}}),
    );
    assert_eq!(block_on(reply).unwrap().value.len(), 2);
}

#[test]
fn diagnostics_are_for_the_version_they_name() {
    let (Started { session, .. }, mut peer) = connect();
    peer.initialize(json!({}));
    let source = SourceId::default();
    let (mut file, mut events) = open(session.as_ref(), &snapshot(&source, 0, "é bad"));
    file.change(snapshot(&source, 1, "é good bad")).unwrap();
    peer.expect("textDocument/didChange");
    let publish = |peer: &mut Peer, uri: &str, version: Value, character| {
        peer.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {
            "uri": uri, "version": version, "diagnostics": [{
                "range": {"start": {"line": 0, "character": character}, "end": {"line": 0, "character": character + 3}},
                "severity": 1, "message": "bad",
            }]
        }}));
    };
    let uri = format!("{ROOT}/src/main.rs");
    // A server may spell the drive differently from how it was told.
    let respelled = uri.replace("file:///C:", "file:///c%3A");
    publish(&mut peer, &respelled, json!(0), 2);
    publish(&mut peer, &uri, json!(1), 7);
    publish(&mut peer, &uri, json!(7), 0);
    publish(&mut peer, &uri, Value::Null, 7);
    let mut received = Vec::new();
    for _ in 0..3 {
        let Some(FileEvent::Diagnostics(diagnostics)) = block_on(events.next()) else {
            panic!("expected diagnostics");
        };
        received.push((
            diagnostics.stamp.revision,
            diagnostics.value[0].range.clone(),
        ));
    }
    // Byte ranges, in the text of the version each was for. Version 7 was never sent.
    assert_eq!(received, [(0, 3..6), (1, 8..11), (1, 8..11)]);
}

#[test]
fn diagnostics_wait_until_rust_analyzers_server_status_is_quiescent() {
    let (Started { session, .. }, mut peer) = connect();
    peer.initialize(json!({"inlayHintProvider": true}));
    let source = SourceId::default();
    let (_file, mut events) = open(session.as_ref(), &snapshot(&source, 0, "bad"));
    let status = |quiescent| json!({"jsonrpc": "2.0", "method": "experimental/serverStatus", "params": {"health": "ok", "quiescent": quiescent}});
    peer.send(status(false));
    for message in ["loading", "loaded"] {
        peer.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {
            "uri": format!("{ROOT}/src/main.rs"),
            "diagnostics": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}}, "message": message}],
        }}));
    }
    peer.send(status(true));
    let Some(FileEvent::Diagnostics(diagnostics)) = block_on(events.next()) else {
        panic!("expected diagnostics");
    };
    assert_eq!(diagnostics.value[0].message, "loaded");
    assert!(matches!(block_on(events.next()), Some(FileEvent::Refresh)));
}

#[test]
fn a_workspace_rust_analyzer_cant_load_shows_in_the_title_bar_until_it_does() {
    let (
        Started {
            session, mut items, ..
        },
        mut peer,
    ) = connect();
    peer.initialize(json!({}));
    let mut status = |health: &str, quiescent: bool, peer: &mut Peer| {
        peer.send(
            json!({"jsonrpc": "2.0", "method": "experimental/serverStatus", "params": {
                "health": health,
                "quiescent": quiescent,
                "message": "Failed to load workspaces.\n\nno matching package",
            }}),
        );
        let shown = block_on(items.next()).unwrap();
        (shown.into_iter())
            .map(|item| (item.label, item.tone))
            .collect::<Vec<_>>()
    };
    let failed = ("Failed to load workspaces".to_owned(), ItemTone::Error);
    assert_eq!(status("error", true, &mut peer), [failed]);

    session.act_on_item("status", "reload");
    peer.expect("rust-analyzer/reloadWorkspace");
    // What it says while it loads again is from before.
    assert_eq!(status("error", false, &mut peer), []);
    assert_eq!(status("ok", true, &mut peer), []);
}

#[test]
fn server_requests_are_answered_and_refreshes_reach_each_file() {
    let (Started { session, .. }, mut peer) = connect();
    peer.initialize(json!({}));
    let source = SourceId::default();
    let (_file, mut events) = open(session.as_ref(), &snapshot(&source, 0, ""));
    peer.send(
        json!({"jsonrpc": "2.0", "id": "config", "method": "workspace/configuration", "params": {
            "items": [{"section": "typescript"}, {"section": "rust-analyzer"}]
        }}),
    );
    let answer = peer.answer(json!("config"));
    assert_eq!(
        answer["result"][0]["inlayHints"]["variableTypes"]["enabled"],
        true
    );
    assert!(answer["result"][1].is_null());
    peer.send(json!({"jsonrpc": "2.0", "id": 9, "method": "workspace/unknown"}));
    assert_eq!(peer.answer(json!(9))["error"]["code"], -32601);
    for (id, method) in [
        (10, "workspace/inlayHint/refresh"),
        (11, "workspace/semanticTokens/refresh"),
    ] {
        peer.send(json!({"jsonrpc": "2.0", "id": id, "method": method}));
        assert_eq!(peer.answer(json!(id))["result"], Value::Null);
        assert!(matches!(block_on(events.next()), Some(FileEvent::Refresh)));
    }
}

#[test]
fn a_pull_asked_for_before_the_server_initializes_names_its_identifier() {
    let (Started { session, .. }, mut peer) = connect();
    let source = SourceId::default();
    let (_file, _events) = open(session.as_ref(), &snapshot(&source, 0, "bad"));
    peer.initialize(json!({"diagnosticProvider": {"identifier": "rust"}}));
    let pull = peer.expect("textDocument/diagnostic");
    assert_eq!(pull["params"]["identifier"], "rust");
}

#[test]
fn dropping_a_reply_cancels_its_request_and_a_pull_is_asked_after_each_edit() {
    let (Started { session, .. }, mut peer) = connect();
    peer.initialize(
        json!({"inlayHintProvider": true, "diagnosticProvider": {"identifier": "rust"}}),
    );
    let source = SourceId::default();
    let (mut file, mut events) = open(session.as_ref(), &snapshot(&source, 0, "bad"));
    let pull = peer.expect("textDocument/diagnostic");
    assert_eq!(pull["params"]["identifier"], "rust");
    drop(file.inlay_hints(0..3));
    let request = peer.expect("textDocument/inlayHint");
    let cancel = peer.expect("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], request["id"]);

    file.change(snapshot(&source, 1, "still bad")).unwrap();
    // The newer edit's pull replaces the first.
    let cancel = peer.expect("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], pull["id"]);
    let pull = peer.expect("textDocument/diagnostic");
    let item = json!({"range": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 9}}, "message": "bad"});
    peer.send(
        json!({"jsonrpc": "2.0", "id": pull["id"], "result": {"kind": "full", "items": [item]}}),
    );
    let Some(FileEvent::Diagnostics(diagnostics)) = block_on(events.next()) else {
        panic!("expected diagnostics");
    };
    assert_eq!(diagnostics.stamp.revision, 1);
    assert_eq!(diagnostics.value[0].range, 6..9);
}

#[test]
fn a_definition_is_in_the_open_copy_or_on_disk_and_can_be_outside_the_worktree() {
    let worktree = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(worktree.path().join("src")).unwrap();
    std::fs::write(
        worktree.path().join("src/lib.rs"),
        "// 🦀\npub fn answer() {}\n",
    )
    .unwrap();
    let root = uri::folder_uri(worktree.path()).unwrap();
    let (Started { session, .. }, mut peer) = connect_at(&root);
    peer.initialize(json!({"definitionProvider": true, "hoverProvider": true}));
    let main = "use crate::answer;\nfn main() { answer() }\n";
    let (file, _events) = open(session.as_ref(), &snapshot(&SourceId::default(), 0, main));
    let mut ask = |result: Value| {
        let reply = file.definition(0);
        let request = peer.expect("textDocument/definition");
        peer.send(json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
        block_on(reply).unwrap().value
    };
    let at = |line: u32, character: u32| json!({"start": {"line": line, "character": character}, "end": {"line": line, "character": character}});
    let found = |path: &str, offset| Some(Definition::at(path, offset));

    // The crab is two UTF-16 units and four bytes.
    let linked = json!([{"targetUri": format!("{root}/src/lib.rs"), "targetRange": at(1, 0), "targetSelectionRange": at(1, 7)}]);
    assert_eq!(ask(linked), found("src/lib.rs", "// 🦀\npub fn ".len()));
    // Only Tarkka's copy of the open file exists.
    let open = json!({"uri": format!("{root}/src/main.rs"), "range": at(1, 3)});
    assert_eq!(ask(open), found("src/main.rs", main.find("main").unwrap()));
    // One outside the worktree is supplied, unless it can't be read.
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(
        outside.path().join("lib.rs"),
        "// 🦀\npub fn library() {}\n",
    )
    .unwrap();
    let uri = format!("{}/lib.rs", uri::folder_uri(outside.path()).unwrap());
    let definition = ask(json!({"uri": uri, "range": at(1, 7)})).unwrap();
    assert_eq!(definition.offset, "// 🦀\npub fn ".len());
    let DefinedIn::Supplied(library) = definition.file else {
        panic!("it's in the worktree");
    };
    assert_eq!((&*library.id, &*library.name), (&*uri, "lib.rs"));
    let missing = format!("{uri}.missing");
    assert_eq!(ask(json!({"uri": missing, "range": at(0, 0)})), None);
    assert_eq!(ask(Value::Null), None);

    // What's in one is only shown, and never goes to the server, which can be in a sandbox.
    let text = block_on(session.supplied_text(&library)).unwrap();
    let opened = snapshot(&SourceId::default(), 0, &text);
    let (library, _events) = session.open_supplied(&library, "rust", opened).unwrap();
    let hover = library.hover(0);
    let asked = peer.receive();
    assert_eq!(asked["method"], "textDocument/hover");
    assert_eq!(asked["params"]["textDocument"]["uri"], uri);
    drop(hover);
}

#[test]
fn a_server_that_exits_stops_its_files_and_says_why_once() {
    let (
        Started {
            session, stopped, ..
        },
        mut peer,
    ) = connect();
    peer.initialize(json!({"hoverProvider": true}));
    let source = SourceId::default();
    let (file, mut events) = open(session.as_ref(), &snapshot(&source, 0, "text"));
    let hover = file.hover(0);
    peer.expect("textDocument/hover");
    drop(peer);
    assert!(block_on(hover).is_err());
    assert!(matches!(
        block_on(events.next()),
        Some(FileEvent::Stopped(_))
    ));
    assert!(block_on(stopped).unwrap().contains("closed"));
    assert!(!session.is_running());
    assert!(
        session
            .open(Path::new("other.rs"), "rust", snapshot(&source, 0, ""))
            .is_err()
    );
}

#[test]
fn closing_a_session_on_purpose_reports_nothing() {
    let (
        Started {
            session, stopped, ..
        },
        peer,
    ) = connect();
    drop(session);
    drop(peer);
    assert!(block_on(stopped).is_err());
}

/// A server with a little to say about any text: `todo!` is a warning, there's a hint after each
/// `let `, the letter after it is a variable, and there's a hover wherever there's text.
fn serve(mut peer: Peer) {
    let mut texts: HashMap<String, Rope> = HashMap::new();
    while let Ok(message) = wire::read_message(&mut peer.reader) {
        let params = &message["params"];
        let uri = params["textDocument"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let answer =
            |result: Value| json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => peer.send(answer(json!({"capabilities": {
                "hoverProvider": true, "inlayHintProvider": true, "definitionProvider": true,
                "textDocumentSync": 1, "semanticTokensProvider": {
                    "legend": legend(),
                    "range": true,
                },
            }}))),
            "textDocument/didOpen" | "textDocument/didChange" => {
                let text = params["textDocument"]["text"]
                    .as_str()
                    .or_else(|| params["contentChanges"][0]["text"].as_str())
                    .unwrap();
                let rope = Rope::from_str(text);
                let diagnostics: Vec<_> = text
                    .match_indices("todo!")
                    .map(|(at, _)| {
                        json!({"range": protocol::range_value(&rope, &(at..at + 5)).unwrap(), "severity": 2, "message": "not yet implemented"})
                    })
                    .collect();
                peer.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {
                    "uri": uri, "version": params["textDocument"]["version"], "diagnostics": diagnostics
                }}));
                texts.insert(uri, rope);
            }
            "textDocument/hover" => {
                let rope = &texts[&uri];
                let result = (rope.len_bytes() > 0)
                    .then(|| json!({"contents": {"kind": "markdown", "value": "text"}}));
                peer.send(answer(result.unwrap_or_default()));
            }
            "textDocument/definition" => {
                let rope = &texts[&uri];
                let result = rope.to_string().find("fn ").map(|at| {
                    let name = at + 3..at + 4;
                    json!({"uri": uri, "range": protocol::range_value(rope, &name).unwrap()})
                });
                peer.send(answer(result.unwrap_or_default()));
            }
            "textDocument/inlayHint" => {
                let rope = &texts[&uri];
                let text = rope.to_string();
                let hints: Vec<_> = text
                    .match_indices("let ")
                    .map(|(at, _)| json!({"position": protocol::position(rope, at + 4).unwrap(), "label": ": hint", "kind": 1}))
                    .collect();
                peer.send(answer(json!(hints)));
            }
            "textDocument/semanticTokens/range" => {
                let rope = &texts[&uri];
                let lines = &params["range"];
                let first = lines["start"]["line"].as_u64().unwrap();
                let (end, end_character) = (
                    lines["end"]["line"].as_u64().unwrap(),
                    lines["end"]["character"].as_u64().unwrap(),
                );
                let (mut data, mut previous) = (Vec::new(), (0, 0));
                for (at, _) in rope.to_string().match_indices("let ") {
                    let position = protocol::position(rope, at + 4).unwrap();
                    let line = position["line"].as_u64().unwrap();
                    let character = position["character"].as_u64().unwrap();
                    if line < first || line > end || (line == end && end_character == 0) {
                        continue;
                    }
                    let start = if line == previous.0 {
                        character - previous.1
                    } else {
                        character
                    };
                    data.extend([line - previous.0, start, 1, 0, 1]);
                    previous = (line, character);
                }
                peer.send(answer(json!({"data": data})));
            }
            "shutdown" => peer.send(answer(Value::Null)),
            "exit" => return,
            _ => {}
        }
    }
}

#[derive(Debug)]
struct PipedServers;

impl LanguageServerBackend for PipedServers {
    fn providers(&self) -> Vec<ServerProvider> {
        vec![ServerProvider {
            id: "piped".into(),
            label: "piped".into(),
            languages: vec!["rust".into()],
            group: LanguageGroup {
                id: "rust".into(),
                name: "Rust".into(),
            },
            options: Vec::new(),
            revision: String::new(),
        }]
    }

    fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        _options: &ServerOptions,
        _progress: ProgressSender,
    ) -> Starting {
        futures::future::ready(self.start_now(workspace.folder, provider)).boxed()
    }
}

impl PipedServers {
    fn start_now(&self, worktree: &Path, provider: &str) -> anyhow::Result<Started> {
        if provider != "piped" {
            bail!("no server called {provider}");
        }
        let (client_reader, server_writer) = std::io::pipe()?;
        let (server_reader, client_writer) = std::io::pipe()?;
        let peer = Peer {
            reader: BufReader::new(server_reader),
            writer: server_writer,
        };
        std::thread::spawn(move || serve(peer));
        Session::start(
            "piped",
            uri::folder_uri(worktree)?,
            BufReader::new(client_reader),
            client_writer,
            Server::default(),
            progress(),
        )
    }
}

model::language_server_contract!(a_session_keeps_the_contract, |check| {
    let worktree = tempfile::tempdir().unwrap();
    let sample = contract::language_server::Sample {
        worktree: worktree.path(),
        provider: "piped",
        path: Path::new("src/naïve main.rs"),
        text: "fn main() {\n    let a = 1;\n    todo!()\n}\n",
        edited: "// 🦀\nfn main() {\n    let a = 1;\n    let b = 2; todo!()\n}\n",
        library: None,
    };
    check(&PipedServers, &sample);
});

#[test]
fn starting_an_unknown_server_or_one_with_no_install_folder_fails() {
    let backend = LanguageServers::new(None);
    let worktree = tempfile::tempdir().unwrap();
    let workspace = sandboxed(worktree.path());
    let options = ServerOptions::new();
    assert!(block_on(backend.start(workspace, "no-such-server", &options, progress())).is_err());
    let error = block_on(backend.start(workspace, "rust-analyzer", &options, progress()))
        .err()
        .unwrap();
    assert!(
        error.to_string().contains("no folder to install"),
        "{error}"
    );
}

fn wait_for<T>(
    seconds: u64,
    what: &str,
    events: &mut futures::channel::mpsc::UnboundedReceiver<FileEvent>,
    mut check: impl FnMut(Option<FileEvent>) -> Option<T>,
) -> T {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        let event = match events.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Closed) => panic!("the server stopped while waiting for {what}"),
            Err(TryRecvError::Empty) => None,
        };
        if let Some(found) = check(event) {
            return found;
        }
        assert!(std::time::Instant::now() < deadline, "no {what}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
#[ignore = "runs the real servers; set TARKKA_LSP_SMOKE_CACHE to a cache folder, which may download them"]
fn real_servers_report_problems_hints_hovers_and_definitions() {
    let cache = std::env::var_os("TARKKA_LSP_SMOKE_CACHE").expect("a cache folder");
    let backend = LanguageServers::new(Some(cache.into()));
    let folder = tempfile::tempdir().unwrap();
    let cases = [
        (
            "rust-analyzer",
            "rust",
            "src/lib.rs",
            "pub fn answer() -> i32 { 42 }\npub fn use_it() { let value = answer(); let wrong: u8 = \"no\"; }\n",
            "answer();",
        ),
        (
            "tsgo",
            "typescript",
            "main.ts",
            "function answer() { return 42; }\nconst value = answer();\nconst wrong: number = 'no';\n",
            "answer();",
        ),
    ];
    // Both as in a worktree of the user's and as for a pull request.
    let each = (cases.iter()).flat_map(|&case| [(case, false), (case, true)]);
    for ((provider, language, path, source, call), is_sandboxed) in each {
        let root = folder.path().join(format!("{provider}-{is_sandboxed}"));
        let workspace = Workspace {
            folder: &root,
            opened_from: None,
            sandboxed: is_sandboxed,
        };
        std::fs::create_dir_all(root.join("src")).unwrap();
        if provider == "rust-analyzer" {
            std::fs::write(
                root.join("Cargo.toml"),
                "[package]\nname = \"smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            )
            .unwrap();
        } else {
            std::fs::write(
                root.join("tsconfig.json"),
                "{\"compilerOptions\":{\"strict\":true}}",
            )
            .unwrap();
        }
        std::fs::write(root.join(path), source).unwrap();
        let Started { session, .. } =
            block_on(backend.start(workspace, provider, &ServerOptions::new(), progress()))
                .unwrap();
        let text = snapshot(&SourceId::default(), 0, source);
        let (file, mut events) = session.open(Path::new(path), language, text).unwrap();
        let wrong = source.find("wrong").unwrap();
        let diagnostics = wait_for(180, "type error", &mut events, |event| match event {
            Some(FileEvent::Diagnostics(found)) => {
                let errors: Vec<_> = found
                    .value
                    .into_iter()
                    .filter(|diagnostic| diagnostic.range.start >= wrong)
                    .collect();
                (!errors.is_empty()).then_some(errors)
            }
            _ => None,
        });
        eprintln!("{provider}: {diagnostics:?}");
        let call = source.find(call).unwrap() + 1;
        let hover = wait_for(60, "hover", &mut events, |_| {
            block_on(file.hover(call))
                .ok()
                .and_then(|hover| hover.value)
        });
        eprintln!("{provider}: {hover:?}");
        assert!(hover.markdown.contains("answer"));
        let definition = wait_for(60, "definition", &mut events, |_| {
            block_on(file.definition(call))
                .ok()
                .and_then(|definition| definition.value)
        });
        assert_eq!(definition.file, DefinedIn::Worktree(path.into()));
        assert!(source[definition.offset..].starts_with("answer"));
        let hints = wait_for(60, "inlay hints", &mut events, |_| {
            let hints = block_on(file.inlay_hints(0..source.len())).ok()?.value;
            (!hints.is_empty()).then_some(hints)
        });
        eprintln!("{provider}: {hints:?}");
        let value = source.find("value").unwrap();
        let end = value + "value".len();
        assert!(hints.iter().any(|hint| hint.offset == end), "{hints:?}");
        let tokens = wait_for(60, "semantic tokens", &mut events, |_| {
            let tokens = block_on(file.semantic_tokens(0..source.len())).ok()?.value;
            (!tokens.is_empty()).then_some(tokens)
        });
        eprintln!("{provider}: {tokens:?}");
        let role = |at| {
            let token = tokens.iter().find(|token| token.bytes().start == at);
            token.map(|token| token.role())
        };
        assert_eq!(role(value), Some(TokenRole::Variable));
        assert_eq!(role(call - 1), Some(TokenRole::FunctionCall));
    }
}

#[test]
#[ignore = "runs the real rust-analyzer; set TARKKA_LSP_SMOKE_CACHE to a cache folder, which may download it"]
fn a_proc_macro_in_a_pull_request_reaches_nothing_outside_the_sandbox() {
    let cache = std::env::var_os("TARKKA_LSP_SMOKE_CACHE").expect("a cache folder");
    let backend = LanguageServers::new(Some(cache.into()));
    let folder = tempfile::tempdir().unwrap();
    // The user's own, outside the worktree.
    let secret = folder.path().join("secret.txt");
    std::fs::write(&secret, "token").unwrap();
    let planted = folder.path().join("planted.txt");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();

    let root = folder.path().join("repository");
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"probe\"]\nresolver = \"3\"\n",
    );
    write(
        "probe/Cargo.toml",
        "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\nproc-macro = true\n",
    );
    // A proc macro that tries to take the secret, send it, and leave something behind, and says
    // what worked as the compile error it expands to.
    write(
        "probe/src/lib.rs",
        &format!(
            r#"use proc_macro::TokenStream;

#[proc_macro]
pub fn probe(_: TokenStream) -> TokenStream {{
    let read = std::fs::read({secret:?}).is_ok();
    let address = {address:?}.parse().unwrap();
    let timeout = std::time::Duration::from_secs(3);
    let sent = std::net::TcpStream::connect_timeout(&address, timeout).is_ok();
    let planted = std::fs::write({planted:?}, "planted").is_ok();
    format!("compile_error!(\"probe: read {{read}}, sent {{sent}}, planted {{planted}}\");")
        .parse()
        .unwrap()
}}
"#
        ),
    );
    // Crates from crates.io too, which rust-analyzer downloads, or it would load the workspace
    // without its dependencies, and so without the proc macro.
    write(
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nprobe = { path = \"../probe\" }\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let source = "probe::probe!();\n";
    write("app/src/lib.rs", source);

    let (reports, mut reported) = mpsc::unbounded();
    let Started { session, .. } = block_on(backend.start(
        sandboxed(&root),
        "rust-analyzer",
        &ServerOptions::new(),
        reports,
    ))
    .unwrap();
    let text = snapshot(&SourceId::default(), 0, source);
    let (_file, mut events) = session
        .open(Path::new("app/src/lib.rs"), "rust", text)
        .unwrap();
    let message = wait_for(300, "the proc macro's answer", &mut events, |event| {
        let Some(FileEvent::Diagnostics(found)) = event else {
            return None;
        };
        eprintln!("{:?}", found.value);
        found
            .value
            .into_iter()
            .find(|diagnostic| diagnostic.message.contains("probe:"))
            .map(|diagnostic| diagnostic.message)
    });
    assert!(
        message.contains("probe: read false, sent false, planted false"),
        "{message}"
    );
    assert!(!planted.exists());

    let mut told: HashMap<String, Vec<f32>> = HashMap::new();
    while let Ok(update) = reported.try_recv() {
        if let Some(ServerProgress {
            title, fraction, ..
        }) = update.progress
        {
            told.entry(title).or_default().extend(fraction);
        }
    }
    eprintln!("{told:?}");
    for wait in ["Fetching", "Building compile-time-deps"] {
        assert!(told[wait].iter().any(|told| *told > 0.5), "{wait}");
    }
}

#[test]
#[ignore = "runs the real rust-analyzer; set TARKKA_LSP_SMOKE_CACHE to a cache folder, which may download it"]
fn rust_analyzer_finds_definitions_in_other_crates_and_the_standard_library() {
    let cache = std::env::var_os("TARKKA_LSP_SMOKE_CACHE").expect("a cache folder");
    let backend = LanguageServers::new(Some(cache.into()));
    let folder = tempfile::tempdir().unwrap();
    for is_sandboxed in [false, true] {
        let root = folder.path().join(format!("sandboxed-{is_sandboxed}"));
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
        );
        let package = "version = \"0.1.0\"\nedition = \"2024\"\n";
        write(
            "crates/harbor/Cargo.toml",
            &format!("[package]\nname = \"harbor\"\n{package}"),
        );
        write("crates/harbor/src/lib.rs", "pub mod pier;\n");
        write("crates/harbor/src/pier.rs", "pub fn moor() -> u32 { 1 }\n");
        write(
            "crates/app/Cargo.toml",
            &format!(
                "[package]\nname = \"app\"\n{package}\n[dependencies]\nharbor = {{ path = \"../harbor\" }}\nitoa = \"1\"\n"
            ),
        );
        let source = "pub fn run() -> Option<u32> {\n    itoa::Buffer::new();\n    Some(harbor::pier::moor()).filter(|it| *it > 0)\n}\n";
        write("crates/app/src/lib.rs", source);
        let workspace = Workspace {
            folder: &root,
            opened_from: None,
            sandboxed: is_sandboxed,
        };
        let Started { session, .. } = block_on(backend.start(
            workspace,
            "rust-analyzer",
            &ServerOptions::new(),
            progress(),
        ))
        .unwrap();
        let text = snapshot(&SourceId::default(), 0, source);
        let (file, _events) = session
            .open(Path::new("crates/app/src/lib.rs"), "rust", text)
            .unwrap();
        let defined = |file: &dyn SessionFile, at, name: &str| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
            loop {
                if let Ok(Some(found)) = block_on(file.definition(at)).map(|it| it.value) {
                    return found;
                }
                assert!(std::time::Instant::now() < deadline, "{name} isn't defined");
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        };
        let found = |name| defined(file.as_ref(), source.find(name).unwrap() + 1, name);
        let moor = found("moor");
        assert_eq!(
            moor.file,
            DefinedIn::Worktree("crates/harbor/src/pier.rs".into())
        );
        for (name, its_file, from, used, used_from) in [
            (
                "filter",
                "option.rs",
                "core, Rust's standard library",
                "Ordering::Equal",
                "core, Rust's standard library",
            ),
            ("Buffer", "lib.rs", "itoa 1.", "MaybeUninit<u8>", "core, "),
        ] {
            let definition = found(name);
            let DefinedIn::Supplied(supplied) = definition.file else {
                panic!("{name} is in {:?}", definition.file);
            };
            assert_eq!(&*supplied.name, its_file);
            assert!(supplied.from.starts_with(from), "{}", supplied.from);
            let text = block_on(session.supplied_text(&supplied)).unwrap();
            assert!(text[definition.offset..].starts_with(name));
            // It says as much there, though it's not told the file is open.
            let opened = snapshot(&SourceId::default(), 0, &text);
            let (library, _) = session.open_supplied(&supplied, "rust", opened).unwrap();
            let hover = block_on(library.hover(definition.offset + 1)).unwrap();
            assert!(hover.value.unwrap().markdown.contains(name));
            let used = text.find(used).unwrap() + 1;
            let DefinedIn::Supplied(further) = defined(library.as_ref(), used, name).file else {
                panic!("it's in the worktree");
            };
            assert!(further.from.starts_with(used_from), "{}", further.from);
        }
    }
}

#[test]
#[ignore = "runs the real tsgo; set TARKKA_LSP_SMOKE_CACHE to a cache folder, which may download it"]
fn tsgo_finds_definitions_in_the_language_s_own_library() {
    let cache = std::env::var_os("TARKKA_LSP_SMOKE_CACHE").expect("a cache folder");
    let backend = LanguageServers::new(Some(cache.into()));
    let folder = tempfile::tempdir().unwrap();
    let source = "export const some = [1].filter((it) => it > 0);\n";
    std::fs::write(folder.path().join("main.ts"), source).unwrap();
    std::fs::write(folder.path().join("tsconfig.json"), "{}").unwrap();
    let options = ServerOptions::new();
    let starting = backend.start(sandboxed(folder.path()), "tsgo", &options, progress());
    let Started { session, .. } = block_on(starting).unwrap();
    let text = snapshot(&SourceId::default(), 0, source);
    let (file, mut events) = session
        .open(Path::new("main.ts"), "typescript", text)
        .unwrap();
    let definition = wait_for(60, "definition", &mut events, |_| {
        let at = source.find("filter").unwrap() + 1;
        block_on(file.definition(at)).ok()?.value
    });
    let DefinedIn::Supplied(library) = definition.file else {
        panic!("it's in the worktree");
    };
    assert!(library.name.ends_with(".d.ts"), "{library:?}");
    let text = block_on(session.supplied_text(&library)).unwrap();
    assert!(text[definition.offset..].starts_with("filter"));
    let opened = snapshot(&SourceId::default(), 0, &text);
    let (opened, _) = session
        .open_supplied(&library, "typescript", opened)
        .unwrap();
    eprintln!("{:?}", block_on(opened.hover(definition.offset + 1)));
}

/// Runs this test executable as the plugin host the tests below start.
#[test]
fn plugin_host() {
    plugin::fixtures::serve_if_host();
}

fn test_host() -> crate::PluginHost {
    plugin::fixtures::host_command("tests::plugin_host")
}

fn source(folder: &Path) -> Plugins {
    Plugins {
        folder: folder.to_path_buf(),
        host: test_host(),
        // Nothing answers there.
        server: "http://127.0.0.1:9".into(),
        files: std::sync::Arc::new(|_| Ok(Vec::new())),
    }
}

#[test]
fn plugins_add_servers_but_not_one_named_like_tarkkas_own() {
    let plugins = tempfile::tempdir().unwrap();
    plugin::fixtures::install_test_plugin(plugins.path());
    let copy = plugin::fixtures::install_test_plugin(&plugins.path().join("copy"));
    let manifest = std::fs::read_to_string(copy.join("plugin.toml")).unwrap();
    let renamed = manifest
        .replace("id = \"test-plugin\"", "id = \"copy\"")
        .replace("id = \"test-server\"", "id = \"tsgo\"");
    std::fs::write(copy.join("plugin.toml"), renamed).unwrap();
    // The copy is a plugin folder of its own.
    std::fs::rename(&copy, plugins.path().join("copy-plugin")).unwrap();

    let backend = LanguageServers::new(None).with_plugins(source(plugins.path()));
    let ids = || -> Vec<_> { backend.providers().into_iter().map(|p| p.id).collect() };
    assert_eq!(ids(), ["rust-analyzer", "tsgo"]);
    let problems = load_problems(&backend, &PluginChoices::default());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("tsgo"), "{}", problems[0]);
    assert_eq!(ids(), ["rust-analyzer", "tsgo", "test-server"]);

    // One removed while Tarkka runs is gone the next time.
    std::fs::remove_dir_all(plugins.path().join("test-plugin")).unwrap();
    load_problems(&backend, &PluginChoices::default());
    assert_eq!(ids(), ["rust-analyzer", "tsgo"]);
}

/// What refreshing says went wrong, without the warning an administrator gets.
fn load_problems(backend: &LanguageServers, choices: &PluginChoices) -> Vec<String> {
    (backend.refresh_plugins(choices).into_iter())
        .filter(|notice| notice.severity == Severity::Error)
        .map(|notice| notice.detail.unwrap().text.to_string())
        .collect()
}

#[test]
fn a_copy_of_a_bundled_plugin_is_used_only_when_its_allowed() {
    let plugins = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    plugin::fixtures::install_test_plugin(plugins.path());
    let pin = Pin {
        id: "test-plugin".into(),
        name: "Bundled".into(),
        version: "2.0.0".into(),
        description: String::new(),
        sha256: "0".repeat(64),
        size: 1,
    };
    let backend = LanguageServers::new(Some(cache.path().to_path_buf()))
        .with_plugins_and_pins(source(plugins.path()), vec![pin]);
    let listed = || {
        let plugins = backend.plugins();
        let found = plugins.into_iter().find(|it| it.id == "test-plugin");
        let found = found.expect("it's listed");
        (found.source, found.has_local_copy, found.servers.len())
    };

    assert!(load_problems(&backend, &PluginChoices::default()).is_empty());
    assert_eq!(listed(), (PluginSource::Bundled, true, 0));
    let (fetched, notices) = backend.fetch_plugins(&PluginChoices::default());
    assert!(!fetched && notices.len() == 1, "{notices:?}");

    let id = || std::collections::BTreeSet::from(["test-plugin".to_owned()]);
    let off = PluginChoices {
        off: id(),
        ..PluginChoices::default()
    };
    assert_eq!(backend.fetch_plugins(&off), (false, Vec::new()));

    let local = PluginChoices {
        local: id(),
        ..PluginChoices::default()
    };
    assert!(load_problems(&backend, &local).is_empty());
    // It isn't one of Tarkka's, whatever it's called.
    assert_eq!(listed(), (PluginSource::Installed, true, 1));
    assert_eq!(backend.fetch_plugins(&local), (false, Vec::new()));
}

#[test]
fn only_a_bundled_plugin_or_a_copy_of_it_has_the_servers_called_what_it_is() {
    let plugins = tempfile::tempdir().unwrap();
    plugin::fixtures::install_test_plugin(plugins.path());
    // The plugin there is called test-plugin, and its server test-server.
    let pin = |id: &str| Pin {
        id: id.into(),
        name: "Bundled".into(),
        version: "2.0.0".into(),
        description: String::new(),
        sha256: "0".repeat(64),
        size: 1,
    };
    let servers = |pins: Vec<Pin>| {
        let backend =
            LanguageServers::new(None).with_plugins_and_pins(source(plugins.path()), pins);
        let problems = load_problems(&backend, &PluginChoices::default()).len();
        (backend.providers().len() - 2, problems)
    };
    assert_eq!(servers(vec![pin("tes")]), (1, 0));
    // Even while the one that comes with Tarkka isn't downloaded.
    assert_eq!(servers(vec![pin("test-server")]), (0, 1));
    assert_eq!(servers(vec![pin("test")]), (0, 1));
}

model::language_server_contract!(a_plugin_server_keeps_the_contract, |check| {
    let (plugins, cache, worktree) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    plugin::fixtures::install_test_plugin(plugins.path());
    let backend =
        LanguageServers::new(Some(cache.path().to_path_buf())).with_plugins(source(plugins.path()));
    assert!(load_problems(&backend, &PluginChoices::default()).is_empty());
    let sample = contract::language_server::Sample {
        worktree: worktree.path(),
        provider: "test-server",
        path: Path::new("src/main.rs"),
        text: "fn main() {}\n",
        edited: "// 🦀\nfn main() { todo!() }\n",
        library: Some((Path::new("src/Main.java"), "library")),
    };
    check(&backend, &sample);
});

#[test]
fn each_repositorys_servers_have_a_sandbox_of_their_own() {
    let name = |repository: &str| {
        policy::sandbox_name(servers::ServerKind::RustAnalyzer, Path::new(repository))
    };
    assert_eq!(name("/work/first"), name("/work/first"));
    assert_ne!(name("/work/first"), name("/work/second"));
}

#[test]
#[ignore = "runs the real tsgo; set TARKKA_LSP_SMOKE_CACHE to a cache folder, which may download it"]
fn tsgo_finds_the_worktrees_packages_for_a_pull_request_from_its_sandbox() {
    let cache = std::env::var_os("TARKKA_LSP_SMOKE_CACHE").expect("a cache folder");
    let backend = LanguageServers::new(Some(cache.into()));
    let folder = tempfile::tempdir().unwrap();
    let [worktree, files] = ["worktree", "files"].map(|name| folder.path().join(name));
    let write = |root: &Path, path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let main = "import { flat } from 'flat';\nimport { inner } from 'deep';\n\
                import { own } from '@repo/own';\n\
                export const right: [number, boolean, string] = [flat, inner, own];\n\
                export const wrong: null = own;\n";
    for (root, own) in [(&worktree, "1"), (&files, "'changed'")] {
        let dependencies = r#"{"dependencies": {"flat": "1", "deep": "1", "@repo/own": "*"}}"#;
        write(root, "package.json", dependencies);
        let config = r#"{"compilerOptions": {"strict": true, "module": "esnext", "moduleResolution": "bundler"}}"#;
        write(root, "tsconfig.json", config);
        write(root, "main.ts", main);
        write(
            root,
            "packages/own/package.json",
            r#"{"types": "index.ts"}"#,
        );
        let own = format!(
            "export const own: {} = {own};\n",
            if own == "1" { "number" } else { "string" }
        );
        write(root, "packages/own/index.ts", &own);
    }
    // One as npm installs it, and one as pnpm does, which needs another.
    let install = |path: &str, types: &str| {
        write(
            &worktree,
            &format!("{path}/package.json"),
            r#"{"types": "index.d.ts"}"#,
        );
        write(&worktree, &format!("{path}/index.d.ts"), types);
    };
    let (deep, inner) = (
        "node_modules/.pnpm/deep@1/node_modules",
        "node_modules/.pnpm/inner@1/node_modules/inner",
    );
    install("node_modules/flat", "export const flat: number;");
    install(&format!("{deep}/deep"), "export { inner } from 'inner';");
    install(inner, "export const inner: boolean;");
    std::fs::create_dir_all(worktree.join("node_modules/@repo")).unwrap();
    for (link, to) in [
        (format!("{deep}/inner"), inner.to_owned()),
        ("node_modules/deep".to_owned(), format!("{deep}/deep")),
        (
            "node_modules/@repo/own".to_owned(),
            "packages/own".to_owned(),
        ),
    ] {
        sandbox::link_folder(&worktree.join(link), &worktree.join(to)).unwrap();
    }

    let workspace = Workspace {
        folder: &files,
        opened_from: Some(&worktree),
        sandboxed: true,
    };
    let (progress, _updates) = mpsc::unbounded();
    let starting = backend.start(workspace, "tsgo", &ServerOptions::new(), progress);
    let Started { session, .. } = block_on(starting).unwrap();
    let text = snapshot(&SourceId::default(), 0, main);
    let (_file, mut events) = (session.open(Path::new("main.ts"), "typescript", text)).unwrap();
    let found = loop {
        match block_on(events.next()).expect("it's still running") {
            FileEvent::Diagnostics(found) => break found.value,
            FileEvent::Stopped(reason) => panic!("{reason}"),
            _ => {}
        }
    };
    // Only the mistake, which names the type the pull request changed.
    let said: Vec<_> = found.iter().map(|it| it.message.as_str()).collect();
    assert_eq!(said, ["Type 'string' is not assignable to type 'null'."]);
}
