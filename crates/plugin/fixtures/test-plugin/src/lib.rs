//! A plugin just big enough to test Tarkka's side of the plugin protocol with. It uses the
//! protocol crate's calling convention directly, without the plugin SDK.
//!
//! Its language server:
//! - Refuses to start when its `depth` option is `refuse`, and never finishes starting when it's
//!   `hang`, counting in `/data/starting` meanwhile.
//! - Publishes diagnostics from `work`, not as files change, as a server that checks in the
//!   background would. Revision 0 says how many bytes the file has on disk, read through the
//!   sandbox, and later ones say how many the edit has.
//! - Answers hover with its options, and for files and folders where it sees each and what's in it,
//!   unless the file's text starts with a command:
//!   - `probe`: what the sandbox lets it do, one `name: ok` or `name: error` per line.
//!   - `spin`: never answers.
//!   - `trap`: panics, which traps.
//!   - `changes`: each `files_changed` it heard, one per line: the paths, or `any`.
//!   - `threads`: reads the file on disk from four threads at once, which each log.
//!   - `thread-trap`: starts a thread that panics, and waits for it forever.
//!   - `idle-thread`: starts a thread that waits forever, as an idle pool's do, and answers.
//!   - `folders`: each folder it was lent beyond its own, with its kind and what's in it, one
//!     per line, then the kinds turned off.
//!   - `reopened`: the revision the file was opened at, and the one it's at.
//!   - `permissions`: each permission asked for, one per line, as `kind: granted` or `kind:` and
//!     why it's withheld.
//!   - `gradle` or `maven` and arguments: runs the worktree's build with them, then says how it went and
//!     whether it sees the folders builds have.
//!   - `item` and a line: shows it in the title bar as a warning about the build with a "Retry
//!     build" action, the label and, after a `|`, what the build said, in which a `/` breaks the
//!     line. The next `item` replaces it, and one with no line removes it. A click on the action
//!     replaces it with one that has none, and that says how many clicks there were.
//!   - `items`: tries to show 50 more, under IDs of their own.
//!   - `clicks`: each click it heard of, one per line, as the item's ID and the action's.
//!   - `download` and URLs: downloads them, then says what came for each, one per line.
//!   - `download-behind` and URLs: downloads them on another thread, which it leaves to it, then
//!     logs, which Tarkka answers meanwhile, and answers.
//! - Refuses a change that leaves the file starting with `diverge`, as a server whose copy went
//!   wrong would.
//! - Puts every definition at the start of `b.txt`, or outside the worktree for `escape`, or at byte
//!   3 of a file it supplies for `library`, called what follows that, or `Base.java`. It answers
//!   hover in a file it supplies with what it was told of it, publishes diagnostics for its ID, and
//!   has no text for one called `Gone.java`.
//! - Gives a hint at the start of the span asked about, and one past the end of the file.
//! - Colors bytes 0..2 as a keyword, plus a token overlapping it and one past the end.

use std::{collections::HashMap, fs, thread};

use plugin_protocol::{
    AskedPermission, Chosen, CodeLens, Completion, Diagnostic, DocumentId, Edit, FileEdit, FileRef,
    Hover, InlayHint, InlayHintKind, ItemIcon, LentFolder, Location, LogLevel, OptionValue,
    Reference, ServerId, Severity, Span, Supplied, TitleBarItem, Token, TokenRole, WORKTREE_DATA,
    build_folder,
    calls::{self, Handler},
    guest, host,
};

plugin_protocol::export!(Plugin);

#[derive(Default)]
struct Plugin {
    /// The plugin's one server, once started.
    server: Option<Server>,
    documents: HashMap<DocumentId, Document>,
    next_document: u32,
    /// What it shows in the title bar.
    item: Option<guest::ShownItem>,
    /// Each click on one it heard of.
    clicks: Vec<String>,
}

struct Server {
    options: String,
    threads: u32,
    /// The folders `plugin.toml` asked for that it was lent.
    folders: Vec<LentFolder>,
    /// The kinds turned off.
    folders_off: Vec<String>,
    permissions: Vec<AskedPermission>,
    /// Each `files_changed` it heard.
    changes: Vec<String>,
}

struct Document {
    /// In the worktree, or the ID of one it supplies.
    path: String,
    supplied: Option<Supplied>,
    text: String,
    revision: u64,
    /// The revision it was opened at.
    opened_at: u64,
    /// The revision its diagnostics were last published for.
    published: Option<u64>,
}

impl Plugin {
    fn text(&self, document: DocumentId) -> &str {
        &self.documents[&document].text
    }

    fn server(&self) -> &Server {
        self.server
            .as_ref()
            .expect("Tarkka starts the server first")
    }
}

impl Handler for Plugin {
    fn start(&mut self, call: calls::Start) -> Result<ServerId, String> {
        if chose(&call.options, "refuse") {
            return Err(format!("{} was told to refuse", call.id));
        }
        if chose(&call.options, "hang") {
            for count in 0_u64.. {
                fs::write("/data/starting", count.to_string()).ok();
                thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        guest::log(LogLevel::Info, format!("{} started", call.id));
        let options = call
            .options
            .iter()
            .map(|option| format!("{}={}", option.key, describe(&option.value)))
            .collect::<Vec<_>>()
            .join(",");
        self.server = Some(Server {
            options,
            threads: call.threads,
            folders: call.folders,
            folders_off: call.folders_off,
            permissions: call.permissions,
            changes: Vec::new(),
        });
        Ok(ServerId(0))
    }

    fn files_changed(&mut self, call: calls::FilesChanged) {
        let heard = call
            .paths
            .map_or_else(|| "any".to_owned(), |paths| paths.join(","));
        self.server.as_mut().unwrap().changes.push(heard);
    }

    fn open(&mut self, call: calls::Open) -> Result<DocumentId, String> {
        let (path, supplied) = match call.file {
            FileRef::Worktree(path) => (path, None),
            FileRef::Supplied(file) => (file.id.clone(), Some(file)),
        };
        if path == "unopenable.rs" {
            return Err("it can't be opened".into());
        }
        let id = DocumentId(self.next_document);
        self.next_document += 1;
        self.documents.insert(
            id,
            Document {
                path,
                supplied,
                text: call.text,
                revision: call.revision,
                opened_at: call.revision,
                published: None,
            },
        );
        Ok(id)
    }

    fn work(&mut self, _: calls::Work) -> bool {
        let Some(document) = self
            .documents
            .values_mut()
            .find(|document| document.published != Some(document.revision))
        else {
            return false;
        };
        let revision = document.revision;
        let message = if revision == 0 {
            match fs::read(format!("/workspace/{}", document.path)) {
                Ok(bytes) => format!("{} bytes on disk", bytes.len()),
                Err(error) => format!("couldn't read it: {error}"),
            }
        } else {
            format!("revision {revision} has {} bytes", document.text.len())
        };
        let end = document.text.len().min(1) as u32;
        guest::call(host::PublishDiagnostics {
            path: document.path.clone(),
            revision,
            diagnostics: vec![Diagnostic {
                span: Span { start: 0, end },
                severity: Severity::Warning,
                message,
                source: Some("test".into()),
            }],
        });
        document.published = Some(revision);
        guest::call(host::Refresh {});
        true
    }

    fn change(&mut self, call: calls::Change) -> Result<(), String> {
        let document = self.documents.get_mut(&call.document).unwrap();
        let mut text = document.text.clone();
        Edit::apply_all(&call.edits, &mut text)?;
        if text.starts_with("diverge") {
            return Err("it went its own way".into());
        }
        document.text = text;
        document.revision = call.revision;
        Ok(())
    }

    fn saved(&mut self, _: calls::Saved) {}

    fn close(&mut self, call: calls::Close) {
        self.documents.remove(&call.document);
    }

    fn hover(&mut self, call: calls::Hover) -> Result<Option<Hover>, String> {
        let text = self.text(call.document);
        let path = &self.documents[&call.document].path;
        let markdown = if let Some(file) = &self.documents[&call.document].supplied {
            format!("{} from {}, which is {}", file.name, file.from, file.id)
        } else if text.starts_with("probe") {
            probe(path)
        } else if text.starts_with("spin") {
            let mut n = 0u64;
            loop {
                n = std::hint::black_box(n.wrapping_add(1));
            }
        } else if text.starts_with("trap") {
            panic!("asked to trap");
        } else if text.starts_with("bulk") {
            // Lists the worktree, then reads what it found and a path out of it.
            let listed = guest::list_files("/workspace", &["skipped"]).unwrap();
            let mut paths: Vec<_> = listed
                .iter()
                .map(|path| format!("/workspace/{path}"))
                .collect();
            paths.push("/workspace/../plugin.toml".into());
            let read: Vec<_> = guest::read_files(paths)
                .into_iter()
                .map(|read| match read {
                    Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                    Err(error) => format!("{error:?}"),
                })
                .collect();
            format!("{}\n{}", listed.join(","), read.join(","))
        } else if text.starts_with("progress") {
            let work = guest::progress("Indexing");
            work.report(Some("3 of 4".into()), Some(0.75));
            drop(work);
            "reported".into()
        } else if text.starts_with("items") {
            for id in 0..50 {
                guest::call(host::SetTitleBarItem {
                    id: format!("extra {id}"),
                    item: TitleBarItem::new(format!("Item {id}")),
                });
            }
            "shown".into()
        } else if let Some(item) = text.strip_prefix("item") {
            let (label, said) = item.split_once('|').unwrap_or((item, ""));
            let mut item = TitleBarItem::warning(label)
                .with_icon(ItemIcon::Build)
                .with_action("retry", "Retry build");
            if !said.is_empty() {
                item = item.with_description(guest::code_block(&said.replace('/', "\n")));
            }
            let is_blank = label.trim().is_empty();
            match &self.item {
                _ if is_blank => self.item = None,
                Some(shown) => shown.set(item),
                None => self.item = Some(guest::show_item(item)),
            }
            "shown".into()
        } else if text.starts_with("clicks") {
            self.clicks.join("\n")
        } else if text.starts_with("reopened") {
            let document = &self.documents[&call.document];
            format!(
                "opened at {}, now {}",
                document.opened_at, document.revision
            )
        } else if text.starts_with("folders") {
            let server = self.server();
            (server.folders.iter())
                .map(|folder| {
                    let mut names: Vec<String> = match fs::read_dir(&folder.guest) {
                        Ok(entries) => (entries.flatten())
                            .map(|entry| entry.file_name().to_string_lossy().into_owned())
                            .collect(),
                        Err(error) => vec![error.to_string()],
                    };
                    names.sort();
                    format!("{} {}: {}", folder.kind, folder.guest, names.join(","))
                })
                .chain([format!("off: {}", server.folders_off.join(","))])
                .collect::<Vec<_>>()
                .join("\n")
        } else if text.starts_with("permissions") {
            (self.server().permissions.iter())
                .map(|permission| match &permission.withheld {
                    None => format!("{}: granted", permission.kind),
                    Some(why) => format!("{}: {why}", permission.kind),
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else if let Some(args) = text.strip_prefix("gradle") {
            let built = guest::run_gradle(Vec::new(), words(args), None);
            format!("{built:?}, sees {:?}", sees_builds())
        } else if let Some(args) = text.strip_prefix("maven") {
            let built = guest::run_maven(Vec::new(), words(args), None);
            format!("{built:?}, sees {:?}", sees_builds())
        } else if let Some(urls) = text.strip_prefix("download-behind") {
            let urls = words(urls);
            thread::spawn(move || guest::download(urls));
            guest::log(LogLevel::Info, "downloading");
            "logged while downloading".into()
        } else if let Some(urls) = text.strip_prefix("download") {
            (guest::download(words(urls)).into_iter())
                .map(|downloaded| match downloaded {
                    Ok(bytes) => {
                        format!("{} bytes: {}", bytes.len(), String::from_utf8_lossy(&bytes))
                    }
                    Err(error) => format!("{error:?}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else if text.starts_with("changes") {
            self.server().changes.join("\n")
        } else if text.starts_with("thread-trap") {
            let thread = thread::spawn(|| panic!("asked to trap on a thread"));
            thread.join().ok();
            loop {
                thread::park();
            }
        } else if text.starts_with("idle-thread") {
            thread::spawn(|| {
                loop {
                    thread::park();
                }
            });
            "started".into()
        } else if text.starts_with("threads") {
            read_on_threads(path, self.server().threads)
        } else if text.starts_with("refuse") {
            return Err("no hover here".into());
        } else {
            format!("options: {}", self.server().options)
        };
        Ok(Some(Hover {
            span: Some(Span { start: 0, end: 1 }),
            markdown,
        }))
    }

    fn definition(&mut self, call: calls::Definition) -> Result<Option<Location>, String> {
        let text = self.text(call.document);
        if let Some(name) = text.strip_prefix("library") {
            let (name, from) = name.split_once(" from ").unwrap_or((name, "library 1.0"));
            let name = match name.trim() {
                "" => "Base.java",
                name => name,
            };
            let file = Supplied {
                id: format!("library/{name}"),
                name: name.into(),
                from: from.into(),
            };
            return Ok(Some(Location::supplied(file, 3)));
        }
        let escape = text.starts_with("escape");
        let path = if escape { "../outside.txt" } else { "b.txt" };
        Ok(Some(Location::new(path, 0)))
    }

    fn act_on_title_bar_item(&mut self, call: calls::ActOnTitleBarItem) {
        self.clicks.push(format!("{} {}", call.item, call.action));
        let Some(shown) = (self.item.as_ref()).filter(|shown| shown.id() == call.item) else {
            return;
        };
        let clicks = self.clicks.len();
        shown.set(TitleBarItem::new(format!("Clicks: {clicks}")));
    }

    fn supplied_text(&mut self, call: calls::SuppliedText) -> Result<String, String> {
        if call.id == "library/Gone.java" {
            return Err("it's gone".into());
        }
        Ok(format!("// {}\nclass Base {{}}\n", call.id))
    }

    fn inlay_hints(&mut self, call: calls::InlayHints) -> Result<Vec<InlayHint>, String> {
        let hint = |offset, label: &str| InlayHint {
            offset,
            label: label.into(),
            kind: InlayHintKind::Type,
            tooltip: None,
        };
        Ok(vec![
            hint(1_000_000, "past the end"),
            hint(call.span.start, ": hint"),
        ])
    }

    fn semantic_tokens(&mut self, _: calls::SemanticTokens) -> Result<Vec<Token>, String> {
        let token = |start, end, role| Token {
            span: Span { start, end },
            role,
        };
        Ok(vec![
            token(1, 3, TokenRole::Variable),
            token(0, 2, TokenRole::Keyword),
            token(1_000_000, 1_000_001, TokenRole::Variable),
        ])
    }

    // Tarkka doesn't ask for these yet.
    fn completions(&mut self, _: calls::Completions) -> Result<Vec<Completion>, String> {
        Ok(Vec::new())
    }

    fn references(&mut self, _: calls::References) -> Result<Vec<Reference>, String> {
        Ok(Vec::new())
    }

    fn prepare_rename(&mut self, _: calls::PrepareRename) -> Result<Option<Span>, String> {
        Ok(None)
    }

    fn rename(&mut self, _: calls::Rename) -> Result<Vec<FileEdit>, String> {
        Err("it can't rename".into())
    }

    fn code_lenses(&mut self, _: calls::CodeLenses) -> Result<Vec<CodeLens>, String> {
        Ok(Vec::new())
    }
}

/// Whether one of `options` is the choice `value`.
fn chose(options: &[OptionValue], value: &str) -> bool {
    let chosen = |option: &OptionValue| matches!(&option.value, Chosen::Choice(it) if it == value);
    options.iter().any(chosen)
}

fn describe(value: &Chosen) -> String {
    match value {
        Chosen::Choice(value) => value.clone(),
        Chosen::Jdk(jdk) => format!("{jdk:?}"),
        Chosen::Strings(strings) => format!("{strings:?}"),
        Chosen::Paths(paths) => (paths.iter())
            .map(|path| match &path.guest {
                Ok(guest) => format!("[{guest}: {}]", contents(guest)),
                Err(why) => format!("[{why}]"),
            })
            .collect(),
    }
}

/// The text of the file at `path`, or the names of what's in the folder there.
fn contents(path: &str) -> String {
    if let Ok(entries) = fs::read_dir(path) {
        let mut names: Vec<_> = (entries.flatten())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        return names.join(" ");
    }
    fs::read_to_string(path).unwrap_or_else(|_| "unreadable".into())
}

/// Reads the file at `path` on disk from four threads at once, each opening it on its own and
/// logging, and says what they read.
fn read_on_threads(path: &str, cores: u32) -> String {
    let threads: Vec<_> = (0..4)
        .map(|index| {
            let path = format!("/workspace/{path}");
            thread::spawn(move || {
                let read = fs::read(path).map_or(0, |bytes| bytes.len());
                guest::log(LogLevel::Debug, format!("thread {index} read {read} bytes"));
                read
            })
        })
        .collect();
    let reads: Vec<String> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap().to_string())
        .collect();
    format!("read {}\ncores: {}", reads.join(","), cores > 0)
}

/// What the sandbox lets the server do, with the open file at `path`.
fn probe(path: &str) -> String {
    let outcome = |name: &str, result: std::io::Result<()>| {
        format!("{name}: {}\n", if result.is_ok() { "ok" } else { "error" })
    };
    [
        outcome("read", fs::read(format!("/workspace/{path}")).map(drop)),
        outcome("read-plugin", fs::read("/plugin/plugin.toml").map(drop)),
        outcome("write-workspace", fs::write("/workspace/new.txt", "x")),
        outcome("write-plugin", fs::write("/plugin/new.txt", "x")),
        outcome("write-data", fs::write("/data/new.txt", "x")),
        outcome(
            "write-worktree-data",
            fs::write(format!("{WORKTREE_DATA}/new.txt"), "x"),
        ),
        outcome("escape", fs::read("/workspace/../outside.txt").map(drop)),
        format!("env: {}\n", std::env::vars().count()),
    ]
    .concat()
}

/// Whether it sees each folder builds have.
fn sees_builds() -> [bool; 3] {
    let folders = [
        build_folder::WORKTREE,
        build_folder::GRADLE,
        build_folder::MAVEN,
    ];
    folders.map(|at| fs::read_dir(at).is_ok())
}

/// The words in `text`.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}
