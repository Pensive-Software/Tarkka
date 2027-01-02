use std::time::{Duration, Instant};

use futures::executor::block_on;
use text::{Rope, SourceId, SourceStamp};

use super::*;
use crate::fixtures::install_test_plugin;
use model::OptionValue;

struct Fixture {
    servers: PluginServers,
    worktree: tempfile::TempDir,
    /// Whether the worktree is a pull request's files rather than the user's own.
    is_pull_request: bool,
    cache: tempfile::TempDir,
    _plugins: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self::with_manifest("")
    }

    /// The test plugin, with `more` at the end of its manifest, looking for folders nowhere.
    fn with_manifest(more: &str) -> Self {
        let plugins = tempfile::tempdir().unwrap();
        let manifest = install_test_plugin(plugins.path()).join("plugin.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        fs::write(&manifest, format!("{text}\n{more}")).unwrap();
        let found = crate::discover(plugins.path(), None);
        assert!(found.problems.is_empty(), "{:?}", found.problems);
        let mut servers = PluginServers {
            places: Some(Places::default()),
            ..PluginServers::default()
        };
        servers.set_host(crate::fixtures::host_command("fixtures::plugin_host"));
        assert!(servers.replace(found.plugins, &[]).is_empty());
        Self {
            servers,
            worktree: tempfile::tempdir().unwrap(),
            is_pull_request: false,
            cache: tempfile::tempdir().unwrap(),
            _plugins: plugins,
        }
    }

    /// Writes `text` to `path` in the worktree.
    fn write(&self, path: &str, text: &str) {
        let path = self.worktree.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Where servers in a sandbox, or those in none, keep what they keep.
    fn kept(&self, sandboxed: bool) -> PathBuf {
        cache::plugins(self.cache.path(), sandboxed)
    }

    fn start(&self) -> Started {
        self.start_with("deep").unwrap()
    }

    fn start_with(&self, depth: &str) -> Result<Started> {
        self.start_reporting(depth).0
    }

    /// Starts it, with where its work goes.
    fn start_reporting(&self, depth: &str) -> (Result<Started>, Updates) {
        self.start_choosing(&choices(&[("depth", depth)]))
    }

    /// Starts it with `options`.
    fn start_choosing(&self, options: &ServerOptions) -> (Result<Started>, Updates) {
        let folder = Some(self.cache.path().to_path_buf());
        let (progress, updates) = mpsc::unbounded();
        let workspace = Workspace {
            folder: self.worktree.path(),
            opened_from: None,
            sandboxed: self.is_pull_request,
        };
        let started =
            block_on(
                self.servers
                    .start(workspace, "test-server", options, folder, progress),
            );
        (started, updates)
    }
}

/// `chosen` as options with text values.
fn choices(chosen: &[(&str, &str)]) -> ServerOptions {
    (chosen.iter())
        .map(|(key, value)| ((*key).to_owned(), OptionValue::Text((*value).to_owned())))
        .collect()
}

fn snapshot(source: &SourceId, revision: usize, text: &str) -> TextSnapshot {
    let stamp = SourceStamp {
        source: source.clone(),
        revision,
    };
    TextSnapshot::new(stamp, &Rope::from_str(text))
}

type Events = mpsc::UnboundedReceiver<FileEvent>;

/// Where a server's work goes.
type Updates = mpsc::UnboundedReceiver<ProgressUpdate>;

fn open(
    session: &dyn LanguageSession,
    path: &str,
    text: &TextSnapshot,
) -> (Box<dyn SessionFile>, Events) {
    session.open(Path::new(path), "rust", text.clone()).unwrap()
}

/// The first event `check` picks out within a while.
fn wait_for<T>(events: &mut Events, mut check: impl FnMut(FileEvent) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match events.try_recv() {
            Ok(event) => {
                if let Some(found) = check(event) {
                    return found;
                }
            }
            Err(_) => {
                assert!(Instant::now() < deadline, "nothing came");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn diagnostics(event: FileEvent) -> Option<Stamped<Vec<Diagnostic>>> {
    match event {
        FileEvent::Diagnostics(found) => Some(found),
        _ => None,
    }
}

#[test]
fn a_plugin_lists_its_servers_with_their_options() {
    let fixture = Fixture::new();
    let [provider] = fixture.servers.providers().try_into().unwrap();
    assert_eq!(provider.id, "test-server");
    assert_eq!(provider.group.id, "rust");
    assert_eq!(
        provider.options[0].default_value(),
        OptionValue::Text("shallow".into())
    );
}

#[test]
fn a_server_named_like_another_is_left_out() {
    let fixture = Fixture::new();
    let found = crate::discover(fixture._plugins.path(), None);
    let problems = PluginServers::default().replace(found.plugins, &["test-server"]);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn a_server_that_refuses_to_start_says_why() {
    let fixture = Fixture::new();
    let Err(error) = fixture.start_with("refuse") else {
        panic!("it started");
    };
    // Just the plugin's reason, which the notice shows.
    assert_eq!(format!("{error:#}"), "test-server was told to refuse");
}

/// As when its language is turned off while it starts, which would otherwise leave it running
/// until Tarkka quits.
#[test]
fn a_server_that_never_finishes_starting_stops_once_nothing_waits_for_it() {
    let fixture = Fixture::new();
    let options = choices(&[("depth", "hang")]);
    let starting = fixture.servers.start(
        Workspace {
            folder: fixture.worktree.path(),
            opened_from: None,
            sandboxed: false,
        },
        "test-server",
        &options,
        Some(fixture.cache.path().to_path_buf()),
        mpsc::unbounded().0,
    );
    let counted = cache::data(&fixture.kept(true), "test-plugin").join("starting");
    let count = || fs::read_to_string(&counted).ok();
    let deadline = Instant::now() + Duration::from_secs(60);
    while count().is_none() {
        assert!(Instant::now() < deadline, "it never got to starting");
        thread::sleep(Duration::from_millis(10));
    }
    drop(starting);
    // It counts every 10 ms while it runs.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let before = count();
        thread::sleep(Duration::from_millis(200));
        if count() == before {
            break;
        }
        assert!(Instant::now() < deadline, "it went on starting");
    }
}

#[test]
fn a_server_hears_which_files_changed_rather_than_that_any_may_have() {
    let fixture = Fixture::new();
    // There already, as a folder made after the watcher started might be heard of before its
    // files are, and then only it, which says anything in it may have changed.
    fixture.write("src/main.rs", "main");
    let Started { session, .. } = fixture.start();
    // The worktree's watched, so this says nothing the watcher didn't.
    session.files_changed(None);
    session.files_changed(Some(&[PathBuf::from("src").join("a.rs"), "b.rs".into()]));
    fixture.write("src/new.rs", "new");
    let text = snapshot(&SourceId::default(), 0, "changes");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    let deadline = Instant::now() + Duration::from_secs(10);
    let heard = loop {
        let heard = block_on(file.hover(0)).unwrap().value.unwrap().markdown;
        if heard.contains("src/new.rs") || Instant::now() > deadline {
            break heard;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut calls = heard.lines();
    assert_eq!(calls.next(), Some("src/a.rs,b.rs"), "{heard}");
    let watched: Vec<_> = calls.flat_map(|call| call.split(',')).collect();
    assert!(watched.contains(&"src/new.rs"), "{heard}");
    assert!(!watched.contains(&"any"), "{heard}");
}

#[test]
fn a_server_reads_the_folders_its_plugin_asks_for_unless_they_are_turned_off() {
    // WASI can't list a folder there, as `sandbox::elevated` says, which this reads the folders by.
    if sandbox::elevated() {
        eprintln!("Skipped, as Tarkka runs as administrator");
        return;
    }
    let mut fixture = Fixture::with_manifest(
        "[[folder]]\nkind = \"jdks\"\nguest = \"/jdks\"\nwhy = \"To compile against\"\n\n\
         [[folder]]\nkind = \"maven-repository\"\nguest = \"/m2\"\nwhy = \"Libraries\"\n",
    );
    let home = tempfile::tempdir().unwrap();
    let java = if cfg!(windows) { "java.exe" } else { "java" };
    for jdk in ["jdk-21", "jdk-25"] {
        let jdk = home.path().join(".jdks").join(jdk);
        fs::create_dir_all(jdk.join("bin")).unwrap();
        fs::write(jdk.join("release"), "").unwrap();
        fs::write(jdk.join("bin").join(java), "").unwrap();
    }
    let maven = home.path().join(".m2/repository");
    fs::create_dir_all(maven.join("org")).unwrap();
    fixture.servers.places = Some(Places {
        home: Some(home.path().to_path_buf()),
        ..Places::default()
    });
    let [plugin] = fixture.servers.plugins().try_into().unwrap();
    let found: Vec<_> = (plugin.folders.iter())
        .map(|folder| (folder.kind.as_str(), folder.found.len()))
        .collect();
    assert_eq!(found, [("jdks", 2), ("maven-repository", 1)]);
    let folders = |fixture: &Fixture| {
        let Started { session, .. } = fixture.start();
        let text = snapshot(&SourceId::default(), 0, "folders");
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        block_on(file.hover(0)).unwrap().value.unwrap().markdown
    };
    // Until Settings says which kinds are off, none is lent, as it might be.
    assert_eq!(folders(&fixture), "off: ");
    fixture.servers.set_folders_off(&FoldersOff::new());
    assert_eq!(
        folders(&fixture),
        "jdks /jdks/jdk-21: bin,release\njdks /jdks/jdk-25: bin,release\n\
         maven-repository /m2: org\noff: "
    );
    let off = FoldersOff::from([("test-plugin".to_owned(), "maven-repository".to_owned())]);
    fixture.servers.set_folders_off(&off);
    assert_eq!(
        folders(&fixture),
        "jdks /jdks/jdk-21: bin,release\njdks /jdks/jdk-25: bin,release\noff: maven-repository"
    );
}

#[test]
fn a_server_is_lent_what_the_user_chose_for_its_options() {
    if sandbox::elevated() {
        eprintln!("Skipped, as Tarkka runs as administrator");
        return;
    }
    let option = |key: &str, kind: &str| {
        format!("[[language_server.option]]\nkey = \"{key}\"\nname = \"x\"\nkind = \"{kind}\"\n\n")
    };
    let mut fixture = Fixture::with_manifest(
        &[
            &option("jdk", "jdk"),
            &option("excluded", "strings"),
            &option("libraries", "paths"),
            "[[folder]]\nkind = \"jdks\"\nguest = \"/jdks\"\nwhy = \"To compile against\"\n",
        ]
        .concat(),
    );
    let machine = tempfile::tempdir().unwrap();
    let jdk = machine.path().join("home/.jdks/jdk-21");
    let java = if cfg!(windows) { "java.exe" } else { "java" };
    fs::create_dir_all(jdk.join("bin")).unwrap();
    fs::write(jdk.join("release"), "").unwrap();
    fs::write(jdk.join("bin").join(java), "").unwrap();
    let libraries = machine.path().join("libraries");
    fs::create_dir_all(libraries.join("classes/org")).unwrap();
    fs::write(libraries.join("gson.jar"), "gson").unwrap();
    fs::write(libraries.join("private.txt"), "beside it").unwrap();
    fixture.servers.places = Some(Places {
        home: Some(machine.path().join("home")),
        ..Places::default()
    });
    fixture.write("own.jar", "own");
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let list = |of: &[&str]| OptionValue::List(of.iter().map(|&it| it.to_owned()).collect());
    let mut options = choices(&[("depth", "deep"), ("jdk", &text(&jdk))]);
    options.insert("excluded".into(), list(&["generated", "out"]));
    options.insert(
        "libraries".into(),
        list(&[
            "own.jar",
            &text(&libraries.join("gson.jar")),
            &text(&libraries.join("classes")),
        ]),
    );
    let heard = |fixture: &Fixture| {
        let Started { session, .. } = fixture.start_choosing(&options).0.unwrap();
        let text = snapshot(&SourceId::default(), 0, "options");
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        block_on(file.hover(0)).unwrap().value.unwrap().markdown
    };
    let told = |jdk: &str| {
        format!(
            "options: depth=deep,jdk={jdk},excluded=[\"generated\", \"out\"],\
             libraries=[/workspace/own.jar: own][/lent/1/gson.jar: gson][/lent/2/classes: org]"
        )
    };
    fixture.servers.set_folders_off(&FoldersOff::new());
    assert_eq!(heard(&fixture), told("Named(\"jdk-21\")"));
    // With the JDKs off, none is lent.
    let off = FoldersOff::from([("test-plugin".to_owned(), "jdks".to_owned())]);
    fixture.servers.set_folders_off(&off);
    assert_eq!(heard(&fixture), told(&format!("Missing({:?})", text(&jdk))));
}

#[test]
fn a_plugin_lists_and_reads_many_files_at_once_only_in_its_folders() {
    let fixture = Fixture::new();
    fixture.write("src/a.rs", "a");
    fixture.write("src/b.rs", "b");
    fixture.write("skipped/c.rs", "c");
    let Started { session, .. } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "bulk");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    let hover = block_on(file.hover(0)).unwrap().value.unwrap();
    assert_eq!(hover.markdown, "src/a.rs,src/b.rs\na,b,Refused");
}

#[test]
fn work_a_plugin_reports_reaches_the_session_as_it_begins_goes_on_and_ends() {
    let fixture = Fixture::new();
    let (started, mut progress) = fixture.start_reporting("deep");
    let Started { session, .. } = started.unwrap();
    // Its sandbox is set up first, which on Windows grants the new worktree.
    let mut setup = Vec::new();
    while let Ok(update) = progress.try_recv() {
        assert_eq!(update.id, SetupProgress::ID);
        setup.push(update.progress);
    }
    if cfg!(windows) {
        let reports = &setup[..setup.len() - 1];
        assert!(
            reports
                .iter()
                .flatten()
                .all(|work| work.title == SetupProgress::TITLE),
            "{setup:?}"
        );
        assert_eq!(setup.last(), Some(&None));
    } else {
        assert_eq!(setup, []);
    }
    let text = snapshot(&SourceId::default(), 0, "progress");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    block_on(file.hover(0)).unwrap();
    let mut next = || progress.try_recv().unwrap();
    let begun = next();
    let indexing = |message: Option<&str>, fraction| {
        Some(ServerProgress {
            title: "Indexing".into(),
            message: message.map(str::to_owned),
            fraction,
        })
    };
    assert_eq!(begun.progress, indexing(None, None));
    // Kept apart from Tarkka's own, such as setting up the sandbox.
    assert!(begun.id.starts_with(PLUGIN_PROGRESS), "{}", begun.id);
    let reported = next();
    assert_eq!(reported.id, begun.id);
    assert_eq!(reported.progress, indexing(Some("3 of 4"), Some(0.75)));
    assert_eq!(
        next(),
        ProgressUpdate {
            id: begun.id,
            progress: None
        }
    );
}

#[test]
fn a_plugins_items_reach_the_session_as_it_shows_changes_and_removes_them() {
    let fixture = Fixture::new();
    let Started {
        session, mut items, ..
    } = fixture.start();
    let mut shown = |text: &str| {
        let text = snapshot(&SourceId::default(), 0, text);
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        block_on(file.hover(0)).unwrap();
        items.next().now_or_never().flatten()
    };
    let item = |label: &str, description: Option<&str>| {
        Some(vec![ServerItem {
            id: "0".into(),
            label: label.into(),
            icon: Some(ItemIcon::Build),
            tone: ItemTone::Warning,
            description: description.map(str::to_owned),
            actions: vec![ItemAction {
                id: "retry".into(),
                label: "Retry build".into(),
            }],
        }])
    };
    assert_eq!(
        shown("item\nBuild failed|Maven said:/offline"),
        item("Build failed", Some("\n```\nMaven said:\noffline\n```"))
    );
    // What shows nothing doesn't join the backticks around it into the end of the block.
    assert_eq!(
        shown("item\nBuild failed|``\u{200b}`/[Fix it](https://a.example)"),
        item(
            "Build failed",
            Some("\n```\n``\u{fffd}`\n[Fix it](https:\n\na.example)\n```")
        )
    );
    assert_eq!(shown("item\nNo JDK"), item("No JDK", None));
    // Nothing to draw again.
    assert_eq!(shown("item\nNo JDK"), None);
    assert_eq!(shown("item"), Some(Vec::new()));
    let many = shown("items").unwrap();
    assert_eq!(many.len(), protocol::TitleBarItem::MOST);
}

#[test]
fn a_click_reaches_the_plugin_unless_its_item_or_action_is_gone() {
    let fixture = Fixture::new();
    let Started {
        session, mut items, ..
    } = fixture.start();
    let text = |text: &str| snapshot(&SourceId::default(), 0, text);
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text("item\nBuild failed"));
    block_on(file.hover(0)).unwrap();
    // Waits for the next change, for as long as the server takes.
    let mut next = || {
        let items = block_on(items.next()).unwrap();
        let labels = items.into_iter().map(|item| item.label);
        labels.collect::<Vec<_>>()
    };
    assert_eq!(next(), ["Build failed"]);
    session.act_on_item("0", "none such");
    session.act_on_item("none such", "retry");
    session.act_on_item("0", "retry");
    assert_eq!(next(), ["Clicks: 1"]);
    // What it shows now has no action, so a click that comes late goes nowhere.
    session.act_on_item("0", "retry");
    let (file, _events) = open(session.as_ref(), "src/lib.rs", &text("clicks"));
    let hover = block_on(file.hover(0)).unwrap().value.unwrap();
    assert_eq!(hover.markdown, "0 retry");
}

#[test]
fn clicks_a_busy_server_has_yet_to_hear_of_count_once() {
    let (stopped, _) = oneshot::channel();
    let (show_items, _items) = model::items_channel();
    let shared = Shared {
        running: AtomicBool::new(true),
        progress: mpsc::unbounded().0,
        state: Mutex::new(SharedState {
            files: HashMap::new(),
            revisions: HashMap::new(),
            items: Vec::new(),
            show_items,
            clicked: Vec::new(),
            stopped: Some(stopped),
        }),
    };
    let item = protocol::TitleBarItem::new("Build failed").with_action("retry", "Retry build");
    shared.set_item("build".into(), Some(item.clone()));
    assert!(shared.click("build", "retry"));
    assert!(!shared.click("build", "retry"));
    assert!(shared.take_click("build", "retry"));
    assert!(shared.click("build", "retry"));
    shared.set_item("build".into(), None);
    assert!(!shared.take_click("build", "retry"));
    // One set again under the same ID can be clicked again.
    shared.set_item("build".into(), Some(item));
    assert!(shared.click("build", "retry"));
}

#[test]
fn an_item_or_action_with_too_long_an_id_is_left_out() {
    let (show_items, mut items) = model::items_channel();
    let shared = Shared {
        running: AtomicBool::new(true),
        progress: mpsc::unbounded().0,
        state: Mutex::new(SharedState {
            files: HashMap::new(),
            revisions: HashMap::new(),
            items: Vec::new(),
            show_items,
            clicked: Vec::new(),
            stopped: None,
        }),
    };
    let longest = "x".repeat(protocol::TitleBarItem::LONGEST_ID);
    let longer = format!("{longest}x");
    let item = protocol::TitleBarItem::new("Build failed")
        .with_action(&longer, "Too long")
        .with_action(&longest, "Retry build");
    shared.set_item(longer, Some(item.clone()));
    shared.set_item(longest.clone(), Some(item));
    let shown = items.next().now_or_never().flatten().unwrap();
    let [shown] = shown.as_slice() else {
        panic!("{} items show", shown.len());
    };
    assert_eq!(shown.id, longest);
    let actions: Vec<_> = shown.actions.iter().map(|action| &action.label).collect();
    assert_eq!(actions, ["Retry build"]);
}

#[test]
fn an_item_shows_as_text_and_actions_of_a_limited_length_and_number() {
    let item = |label: &str| protocol::TitleBarItem::new(label);
    let of = |item: protocol::TitleBarItem| shown_item("build".into(), item);
    let shown = |label: &str, description: &str| {
        of(item(label).with_description(description)).map(|shown| (shown.label, shown.description))
    };
    let (label, description) = shown(
        " Build\r\n\u{202e}failed\u{200b} ",
        "  at a\r\n\tat\u{0} b\u{202e}\n\n",
    )
    .unwrap();
    assert_eq!(label, "Build failed");
    assert_eq!(
        description.as_deref(),
        Some("  at a\n    at\u{fffd} b\u{fffd}")
    );
    assert_eq!(shown("No JDK", " \n").unwrap().1, None);
    assert_eq!(shown(" \u{200b}\n", "why"), None);

    let (label, description) = shown(&"é".repeat(300), &"é\n".repeat(9_000)).unwrap();
    let length = |text: &str| text.chars().count();
    // With what says it was cut.
    assert_eq!(length(&label), protocol::TitleBarItem::LONGEST_LABEL + 1);
    assert_eq!(
        length(&description.unwrap()),
        protocol::TitleBarItem::LONGEST_DESCRIPTION + 1
    );
    let whole = "x".repeat(protocol::TitleBarItem::LONGEST_LABEL);
    assert_eq!(shown(&whole, "").unwrap().0, whole);

    let many = ["Retry\nbuild", " \u{200b}", "b", "c", "d"];
    let many = (many.into_iter()).fold(item("Build failed"), |item, label| {
        item.with_action(label, label)
    });
    let actions = of(many).unwrap().actions.into_iter();
    let labels: Vec<_> = actions.map(|action| action.label).collect();
    assert_eq!(labels, ["Retry build", "b", "c"]);
}

#[test]
fn diagnostics_from_background_work_are_stamped_with_their_revision() {
    let fixture = Fixture::new();
    fixture.write("src/main.rs", "fn main() {}");
    let Started { session, .. } = fixture.start();
    let source = SourceId::default();
    let first = snapshot(&source, 0, "fn main() { edited }");
    let (mut file, mut events) = open(session.as_ref(), "src/main.rs", &first);
    // It read the file through its sandbox, so it counts the bytes on disk.
    let found = wait_for(&mut events, diagnostics);
    assert_eq!(found.stamp, *first.stamp());
    assert_eq!(found.value[0].message, "12 bytes on disk");
    assert_eq!(found.value[0].range, 0..1);
    assert!(matches!(wait_for(&mut events, Some), FileEvent::Refresh));

    let second = snapshot(&source, 1, "abc");
    file.change(second.clone()).unwrap();
    let found = wait_for(&mut events, diagnostics);
    assert_eq!(found.stamp, *second.stamp());
    assert_eq!(found.value[0].message, "revision 1 has 3 bytes");
    assert!(cache::data(&fixture.kept(true), "test-plugin").is_dir());
}

#[test]
fn answers_are_checked_against_the_text_they_were_for() {
    let fixture = Fixture::new();
    fixture.write("b.txt", "target");
    let Started { session, .. } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "fn main() {}");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);

    let hover = block_on(file.hover(3)).unwrap();
    assert_eq!(hover.stamp, *text.stamp());
    let hover = hover.value.unwrap();
    assert_eq!(
        (hover.range, hover.markdown.as_str()),
        (Some(0..1), "options: depth=deep")
    );
    let definition = block_on(file.definition(3)).unwrap().value.unwrap();
    assert_eq!(definition, Definition::at("b.txt", 0));
    // The hint past the end of the file is dropped.
    let hints = block_on(file.inlay_hints(4..8)).unwrap().value;
    let offsets: Vec<_> = hints.iter().map(|hint| hint.offset).collect();
    assert_eq!(offsets, [4]);
    // So are the token past the end and the one overlapping another.
    let tokens = block_on(file.semantic_tokens(0..12)).unwrap().value;
    let found: Vec<_> = tokens.iter().map(|t| (t.bytes(), t.role())).collect();
    assert_eq!(found, [(0..2, TokenRole::Keyword)]);
}

#[test]
fn a_server_reaches_only_what_it_was_lent() {
    let fixture = Fixture::new();
    fixture.write("probe.rs", "probe");
    fs::write(
        fixture
            .worktree
            .path()
            .parent()
            .unwrap()
            .join("outside.txt"),
        "secret",
    )
    .ok();
    let Started { session, .. } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "probe");
    let (file, _events) = open(session.as_ref(), "probe.rs", &text);
    let hover = block_on(file.hover(0)).unwrap().value.unwrap();
    assert_eq!(
        hover.markdown.lines().collect::<Vec<_>>(),
        [
            "read: ok",
            "read-plugin: ok",
            "write-workspace: error",
            "write-plugin: error",
            "write-data: ok",
            "write-worktree-data: ok",
            "escape: error",
            "env: 0",
        ]
    );
    assert!(!fixture.worktree.path().join("new.txt").exists());
}

#[test]
fn each_worktree_has_data_of_its_own_until_it_is_gone() {
    let mut fixture = Fixture::new();
    let data = cache::worktree_data(&fixture.kept(true), "test-plugin");
    let of = |fixture: &Fixture| data.join(sandbox::path_key(fixture.worktree.path()));
    fixture.hover("probe");
    let first = of(&fixture);
    assert!(first.join("new.txt").is_file());
    // Another worktree's server sees none of it, and starting it removes what's kept for one
    // that's gone.
    fixture.worktree = tempfile::tempdir().unwrap();
    drop(fixture.start());
    assert_eq!(fs::read_dir(of(&fixture)).unwrap().count(), 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while first.exists() {
        assert!(Instant::now() < deadline, "it's still kept");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_definition_outside_the_worktree_is_dropped() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "escape");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    assert_eq!(block_on(file.definition(0)).unwrap().value, None);
}

/// What the file at the definition the test plugin gives for `text` is.
fn defined_in(session: &dyn LanguageSession, text: &str) -> Option<Definition> {
    let text = snapshot(&SourceId::default(), 0, text);
    let (file, _events) = open(session, "src/main.rs", &text);
    block_on(file.definition(0)).unwrap().value
}

#[test]
fn a_definition_can_be_in_a_file_the_server_supplies() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let definition = defined_in(session.as_ref(), "library").unwrap();
    let base = SuppliedFile {
        id: "library/Base.java".into(),
        name: "Base.java".into(),
        from: "library 1.0".into(),
    };
    assert_eq!(definition.file, DefinedIn::Supplied(base.clone()));
    assert_eq!(definition.offset, 3);
    let text = block_on(session.supplied_text(&base)).unwrap();
    assert_eq!(text, "// library/Base.java\nclass Base {}\n");

    // The worktree has a file where its ID would be a path, which is another file.
    fixture.write("library/Base.java", "mine");
    let text = snapshot(&SourceId::default(), 0, &text);
    let (supplied, mut none) = session.open_supplied(&base, "java", text).unwrap();
    let mine = snapshot(&SourceId::default(), 0, "mine");
    let (_mine, mut events) = open(session.as_ref(), "library/Base.java", &mine);
    let hover = block_on(supplied.hover(0)).unwrap().value.unwrap();
    let told = "Base.java from library 1.0, which is library/Base.java";
    assert_eq!(hover.markdown, told);
    assert_eq!(
        wait_for(&mut events, diagnostics).stamp,
        *mine.stamp(),
        "they're for the worktree's"
    );
    while let Ok(event) = none.try_recv() {
        assert!(diagnostics(event).is_none(), "one it supplies has none");
    }
}

#[test]
fn a_file_the_server_supplies_shows_only_its_name() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let long = "a".repeat(300);
    for (named, shown) in [
        ("java/lang/String.java", Some("String.java")),
        ("Größe.java", Some("Größe.java")),
        // It would show as `Stringexe.java`.
        ("String\u{202e}avaj.exe", None),
        ("Str\u{200b}ing.java", None),
        (&long, None),
        ("..\\..\\String.java", Some("String.java")),
        ("java/..", None),
        ("java/", None),
    ] {
        let definition = defined_in(session.as_ref(), &format!("library {named}"));
        let name = definition.map(|definition| match definition.file {
            DefinedIn::Supplied(file) => file.name.to_string(),
            DefinedIn::Worktree(path) => panic!("{path:?} is in the worktree"),
        });
        assert_eq!(name.as_deref(), shown, "{named}");
    }
    let from = |from: &str| {
        let definition = defined_in(session.as_ref(), &format!("library A.java from {from}"));
        match definition.unwrap().file {
            DefinedIn::Supplied(file) => file.from.to_string(),
            DefinedIn::Worktree(path) => panic!("{path:?} is in the worktree"),
        }
    };
    assert_eq!(from("lib\u{202e}rary 2.0"), "library 2.0");
    assert_eq!(from(&"é".repeat(300)), "é".repeat(100));
}

#[test]
fn a_file_the_server_no_longer_has_says_why() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let gone = SuppliedFile {
        id: "library/Gone.java".into(),
        name: "Gone.java".into(),
        from: "library 1.0".into(),
    };
    let error = block_on(session.supplied_text(&gone)).unwrap_err();
    assert_eq!(error.to_string(), "it's gone");
    assert!(session.is_running());
    let answer = session.supplied_text(&gone);
    drop(session);
    // Whether it was asked or not, something answers.
    assert!(block_on(answer).is_err());
}

#[test]
fn a_refusal_is_an_error_for_that_request_alone() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let source = SourceId::default();
    let (file, _events) = open(
        session.as_ref(),
        "src/main.rs",
        &snapshot(&source, 0, "refuse"),
    );
    let error = block_on(file.hover(0)).unwrap_err();
    assert_eq!(error.to_string(), "no hover here");
    let (unopened, _events) = open(session.as_ref(), "unopenable.rs", &snapshot(&source, 0, ""));
    let error = block_on(unopened.hover(0)).unwrap_err();
    assert!(error.to_string().contains("wouldn't open"), "{error}");
    assert!(session.is_running());
}

#[test]
fn a_trap_stops_the_server_and_says_why() {
    let fixture = Fixture::new();
    let Started {
        session, stopped, ..
    } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "trap");
    let (file, mut events) = open(session.as_ref(), "src/main.rs", &text);
    assert!(block_on(file.hover(0)).is_err());
    let reason = block_on(stopped).unwrap();
    assert!(reason.starts_with("It failed"), "{reason}");
    assert!(!session.is_running());
    wait_for(&mut events, |event| {
        matches!(event, FileEvent::Stopped(_)).then_some(())
    });
}

#[test]
fn a_server_reads_files_from_threads_of_its_own() {
    let fixture = Fixture::new();
    fixture.write("src/main.rs", "on disk");
    let Started { session, .. } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "threads");
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    let hover = block_on(file.hover(0)).unwrap().value.unwrap();
    assert_eq!(hover.markdown, "read 7,7,7,7\ncores: true");
}

#[test]
fn a_thread_that_traps_stops_the_server_and_says_why() {
    let fixture = Fixture::new();
    let Started {
        session, stopped, ..
    } = fixture.start();
    // Its main thread waits on the one that traps, so only being woken stops it.
    let text = snapshot(&SourceId::default(), 0, "thread-trap");
    let (file, mut events) = open(session.as_ref(), "src/main.rs", &text);
    assert!(block_on(file.hover(0)).is_err());
    let reason = block_on(stopped).unwrap();
    assert!(reason.starts_with("It failed: thread 1 failed"), "{reason}");
    assert!(!session.is_running());
    wait_for(&mut events, |event| {
        matches!(event, FileEvent::Stopped(_)).then_some(())
    });
}

#[test]
fn a_compiled_module_is_kept_for_the_next_run() {
    let fixture = Fixture::new();
    drop(fixture.start());
    let compiled = cache::modules(&fixture.kept(true), "test-plugin");
    let kept: Vec<_> = fs::read_dir(&compiled).unwrap().flatten().collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].path().extension().is_some_and(|ext| ext == "cwasm"));
    // Another run loads it rather than compiling.
    drop(fixture.start());
    assert_eq!(fs::read_dir(&compiled).unwrap().count(), 1);
}

#[test]
fn closing_a_session_interrupts_a_call_that_never_ends() {
    let fixture = Fixture::new();
    let Started {
        session, stopped, ..
    } = fixture.start();
    let text = snapshot(&SourceId::default(), 0, "spin");
    let (file, mut events) = open(session.as_ref(), "src/main.rs", &text);
    let reply = file.hover(0);
    // Let the call start before closing.
    thread::sleep(Duration::from_millis(100));
    drop(session);
    assert!(block_on(reply).is_err());
    wait_for(&mut events, |event| {
        matches!(event, FileEvent::Stopped(_)).then_some(())
    });
    // Closing on purpose isn't reported.
    assert!(block_on(stopped).is_err());
}

#[test]
fn a_change_sends_only_what_differs_between_whole_characters() {
    let cases = [
        ("fn main() {}", "fn main() { x }", 11..11, " x "),
        ("fn main() { x }", "fn main() {}", 11..14, ""),
        ("aaa", "aaaa", 3..3, "a"),
        ("same", "same", 4..4, ""),
        ("", "new", 0..0, "new"),
        // é and è share their first byte, and 🦀 and 🦞 their first three.
        ("café!", "cafè!", 3..5, "è"),
        ("a🦀b", "a🦞b", 1..5, "🦞"),
    ];
    for (old, new, span, text) in cases {
        let edit = edit(&Rope::from_str(old), &Rope::from_str(new));
        assert_eq!(
            (edit.span.range(), edit.text.as_str()),
            (span, text),
            "{old} to {new}"
        );
        let mut applied = old.to_owned();
        edit.apply(&mut applied).unwrap();
        assert_eq!(applied, new);
    }
}

#[test]
fn a_file_whose_change_did_not_fit_is_opened_again_whole() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let source = SourceId::default();
    let (mut file, _events) = open(session.as_ref(), "src/main.rs", &snapshot(&source, 0, "a"));
    let hover = |file: &dyn SessionFile| block_on(file.hover(0)).unwrap().value.unwrap().markdown;
    file.change(snapshot(&source, 1, "diverged")).unwrap();
    file.change(snapshot(&source, 2, "reopened")).unwrap();
    assert_eq!(hover(file.as_ref()), "opened at 1, now 2");
    assert!(session.is_running());
}

#[test]
fn a_file_opened_again_goes_on_from_the_revision_it_had() {
    let fixture = Fixture::new();
    let Started { session, .. } = fixture.start();
    let source = SourceId::default();
    let hover = |file: &dyn SessionFile| block_on(file.hover(0)).unwrap().value.unwrap().markdown;
    let (mut file, _events) = open(
        session.as_ref(),
        "src/main.rs",
        &snapshot(&source, 0, "reopened"),
    );
    assert_eq!(hover(file.as_ref()), "opened at 0, now 0");
    file.change(snapshot(&source, 1, "reopened ")).unwrap();
    drop(file);
    // So diagnostics a thread was still working out for its text before can't land on this.
    let (file, _events) = open(
        session.as_ref(),
        "src/main.rs",
        &snapshot(&source, 2, "reopened"),
    );
    assert_eq!(hover(file.as_ref()), "opened at 2, now 2");
}

/// Answers each URL with its last part, except `missing`, and waits on those on `slow.example`
/// until the server stops.
#[derive(Debug, Default)]
struct Repository {
    /// Set once a download on `slow.example` began.
    waiting: AtomicBool,
    /// Set once one saw the server had stopped.
    gave_up: AtomicBool,
}

impl Fetch for Repository {
    fn fetch(
        &self,
        url: &str,
        _: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, protocol::DownloadError> {
        if url.starts_with("https://slow.example/") {
            self.waiting.store(true, Ordering::Release);
            while !cancelled() {
                thread::sleep(Duration::from_millis(10));
            }
            self.gave_up.store(true, Ordering::Release);
            return Err(protocol::DownloadError::Failed("stopped".into()));
        }
        match url.rsplit('/').next().unwrap() {
            "missing" => Err(protocol::DownloadError::NotFound),
            name => Ok(format!("file {name}").into_bytes()),
        }
    }
}

const ASKS_FOR_NETWORK: &str =
    "[[permission]]\nkind = \"network\"\nwhy = \"To download libraries\"\n";

impl Fixture {
    /// Downloads from `repository` rather than the internet.
    fn downloading_from(mut self, repository: Arc<Repository>) -> Self {
        self.servers.set_fetch(repository);
        self
    }

    /// What the server answers to a hover on a file holding `text`.
    fn hover(&self, text: &str) -> String {
        let Started { session, .. } = self.start();
        let text = snapshot(&SourceId::default(), 0, text);
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        block_on(file.hover(0)).unwrap().value.unwrap().markdown
    }

    /// Trusts the test plugin as it is.
    fn trust(&mut self) {
        let [plugin] = self.servers.plugins().try_into().unwrap();
        self.servers
            .set_trusted(Trusted::from([(plugin.id, plugin.fingerprint)]));
    }
}

#[test]
fn a_plugin_has_the_permissions_it_asks_for_only_once_it_is_trusted() {
    let mut fixture = Fixture::with_manifest(ASKS_FOR_NETWORK).downloading_from(Arc::default());
    let [plugin] = fixture.servers.plugins().try_into().unwrap();
    assert_eq!(plugin.permissions[0].label, "Download files");
    assert_eq!(plugin.permissions[0].why, "To download libraries");
    assert_eq!(plugin.source, PluginSource::Installed);
    let download = "download https://repo.example/a.jar https://repo.example/missing \
                    http://repo.example/b.jar";
    // Until Settings says which are trusted, none is, as it might not be.
    assert_eq!(
        fixture.hover("permissions"),
        "network: Test plugin may not download files yet, as Tarkka hadn't read whether you \
         trust it when this server started. Its servers that start from now on will know."
    );
    assert_eq!(
        fixture.hover(download),
        "NotAllowed\nNotAllowed\nNotAllowed"
    );
    fixture.servers.set_trusted(Trusted::new());
    let untrusted = "network: Test plugin may not download files, as Tarkka doesn't trust it. To \
                     trust it, turn on Trusted on its page in Settings > Plugins. Its servers \
                     that start after that may.";
    assert_eq!(fixture.hover("permissions"), untrusted);
    // Trusting another build of it doesn't trust this one.
    fixture
        .servers
        .set_trusted(Trusted::from([(plugin.id.clone(), "0".repeat(32))]));
    assert_eq!(fixture.hover("permissions"), untrusted);
    fixture.trust();
    assert_eq!(fixture.hover("permissions"), "network: granted");
    assert_eq!(
        fixture.hover(download),
        "10 bytes: file a.jar\nNotFound\nRefused"
    );
}

#[test]
fn a_trusted_plugin_that_asks_for_no_permission_downloads_nothing() {
    let mut fixture = Fixture::new().downloading_from(Arc::default());
    fixture.trust();
    assert_eq!(fixture.hover("permissions"), "");
    assert_eq!(
        fixture.hover("download https://repo.example/a.jar"),
        "NotAllowed"
    );
}

#[test]
fn only_a_trusted_plugin_runs_a_build_and_sees_what_it_made() {
    let mut fixture =
        Fixture::with_manifest("[[permission]]\nkind = \"build-tools\"\nwhy = \"To ask it\"\n");
    fixture.servers.set_files(Arc::new(|_| Ok(Vec::new())));
    fixture.servers.set_trusted(Trusted::new());
    assert!((fixture.hover("permissions")).starts_with(
        "build-tools: Test plugin may not run the project's build, as Tarkka doesn't trust it."
    ));
    assert_eq!(
        fixture.hover("gradle help"),
        "Err(NotAllowed), sees [false, false, false]"
    );
    fixture.trust();
    let sees = "sees [true, true, true]";
    // It's asked, though the worktree has none.
    assert_eq!(
        fixture.hover("gradle help"),
        format!("Err(NoWrapper), {sees}")
    );
    assert_eq!(
        fixture.hover("maven validate"),
        format!(
            "Err(NoMaven(\"The project has no Maven wrapper that says which Maven it uses, and no \
             Maven was found on this machine.\")), {sees}"
        )
    );
}

#[test]
fn only_a_trusted_plugin_in_the_users_own_worktree_has_no_sandbox() {
    let mut fixture = Fixture::new();
    let started = |fixture: &mut Fixture| {
        fixture.cache = tempfile::tempdir().unwrap();
        drop(fixture.start());
        // Each keeps its compiled module apart, as one in no sandbox runs what's in it.
        [true, false]
            .map(|sandboxed| cache::modules(&fixture.kept(sandboxed), "test-plugin").exists())
    };
    let (in_sandbox, in_none) = ([true, false], [false, true]);
    // Before Settings says which are trusted, and then when this one isn't.
    assert_eq!(started(&mut fixture), in_sandbox);
    fixture.servers.set_trusted(Trusted::new());
    assert_eq!(started(&mut fixture), in_sandbox);
    fixture.trust();
    assert_eq!(started(&mut fixture), in_none);
    fixture.is_pull_request = true;
    assert_eq!(started(&mut fixture), in_sandbox);
}

#[test]
fn a_plugin_changed_since_it_was_trusted_is_not_trusted() {
    let first = Fixture::with_manifest(ASKS_FOR_NETWORK);
    let changed = Fixture::with_manifest(&format!("{ASKS_FOR_NETWORK}# changed\n"));
    let fingerprint = |fixture: &Fixture| fixture.servers.plugins()[0].fingerprint.clone();
    assert_ne!(fingerprint(&first), fingerprint(&changed));
    assert_eq!(
        fingerprint(&first),
        fingerprint(&Fixture::with_manifest(ASKS_FOR_NETWORK))
    );
}

#[test]
fn a_download_lets_the_plugin_go_on_and_ends_as_its_server_stops() {
    let repository = Arc::new(Repository::default());
    let mut fixture = Fixture::with_manifest(ASKS_FOR_NETWORK).downloading_from(repository.clone());
    fixture.trust();
    let Started { session, .. } = fixture.start();
    let text = snapshot(
        &SourceId::default(),
        0,
        "download-behind https://slow.example/a.jar",
    );
    let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
    // It logs while the download waits, which Tarkka answers meanwhile.
    let hover = block_on(file.hover(0)).unwrap().value.unwrap();
    assert_eq!(hover.markdown, "logged while downloading");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !repository.waiting.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "it never downloaded");
        thread::sleep(Duration::from_millis(10));
    }
    drop((file, session));
    while !repository.gave_up.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "the download went on");
        thread::sleep(Duration::from_millis(10));
    }
}
