//! A plugin just big enough to test Tarkka's side of `wit/plugin.wit` with.
//!
//! Its language server:
//! - Refuses to start when its `depth` option is `refuse`.
//! - Publishes diagnostics from `work`, not as files change, as a server that checks in the
//!   background would. Revision 0 says how many bytes the file has on disk, read through the
//!   sandbox, and later ones say how many the edit has.
//! - Answers hover with its options, unless the file's text starts with a command:
//!   - `probe`: what the sandbox lets it do, one `name: ok` or `name: error` per line.
//!   - `spin`: never answers.
//!   - `trap`: panics, which traps.
//!   - `changes`: each `files-changed` it heard, one per line: the paths, or `any`.
//! - Puts every definition at the start of `b.txt`, or outside the worktree for `escape`.
//! - Gives a hint at the start of the span asked about, and one past the end of the file.
//! - Colors bytes 0..2 as a keyword, plus a token overlapping it and one past the end.

use std::{
    cell::{Cell, RefCell},
    fs,
    rc::{Rc, Weak},
};

wit_bindgen::generate!({
    path: "../../wit",
    world: "plugin",
});

use exports::tarkka::plugin::language_server::{
    Document, Guest, GuestDocument, GuestServer, Server as ServerHandle,
};
use tarkka::plugin::{
    host::{LogLevel, log},
    language_events::{publish_diagnostics, refresh},
    language_types::{
        Diagnostic, Hover, InlayHint, InlayHintKind, Location, OptionValue, Severity, Span, Token,
        TokenRole,
    },
};

struct Plugin;

export!(Plugin);

impl Guest for Plugin {
    type Server = Server;
    type Document = Open;
}

struct Server {
    options: String,
    documents: RefCell<Vec<Weak<State>>>,
    /// Each `files-changed` it heard.
    changes: Rc<RefCell<Vec<String>>>,
}

struct State {
    path: String,
    text: RefCell<String>,
    revision: Cell<u64>,
    /// The revision its diagnostics were last published for.
    published: Cell<Option<u64>>,
}

struct Open {
    state: Rc<State>,
    options: String,
    changes: Rc<RefCell<Vec<String>>>,
}

impl GuestServer for Server {
    fn start(id: String, options: Vec<OptionValue>) -> Result<ServerHandle, String> {
        if options.iter().any(|option| option.value == "refuse") {
            return Err(format!("{id} was told to refuse"));
        }
        log(LogLevel::Info, &format!("{id} started"));
        let options = options
            .iter()
            .map(|option| format!("{}={}", option.key, option.value))
            .collect::<Vec<_>>()
            .join(",");
        Ok(ServerHandle::new(Self {
            options,
            documents: RefCell::new(Vec::new()),
            changes: Rc::default(),
        }))
    }

    fn files_changed(&self, paths: Option<Vec<String>>) {
        let heard = paths.map_or_else(|| "any".to_owned(), |paths| paths.join(","));
        self.changes.borrow_mut().push(heard);
    }

    fn open(&self, path: String, _language: String, text: String) -> Result<Document, String> {
        if path == "unopenable.rs" {
            return Err("it can't be opened".into());
        }
        let state = Rc::new(State {
            path,
            text: RefCell::new(text),
            revision: Cell::new(0),
            published: Cell::new(None),
        });
        self.documents.borrow_mut().push(Rc::downgrade(&state));
        Ok(Document::new(Open {
            state,
            options: self.options.clone(),
            changes: self.changes.clone(),
        }))
    }

    fn work(&self) -> bool {
        let mut documents = self.documents.borrow_mut();
        documents.retain(|document| document.strong_count() > 0);
        let Some(state) = documents
            .iter()
            .filter_map(Weak::upgrade)
            .find(|state| state.published.get() != Some(state.revision.get()))
        else {
            return false;
        };
        let revision = state.revision.get();
        let message = if revision == 0 {
            match fs::read(format!("/workspace/{}", state.path)) {
                Ok(bytes) => format!("{} bytes on disk", bytes.len()),
                Err(error) => format!("couldn't read it: {error}"),
            }
        } else {
            format!("revision {revision} has {} bytes", state.text.borrow().len())
        };
        let end = state.text.borrow().len().min(1) as u32;
        publish_diagnostics(
            &state.path,
            revision,
            &[Diagnostic {
                span: Span { start: 0, end },
                severity: Severity::Warning,
                message,
                source: Some("test".into()),
            }],
        );
        state.published.set(Some(revision));
        refresh();
        true
    }
}

impl GuestDocument for Open {
    fn change(&self, revision: u64, text: String) {
        *self.state.text.borrow_mut() = text;
        self.state.revision.set(revision);
    }

    fn saved(&self) {}

    fn hover(&self, _offset: u32) -> Result<Option<Hover>, String> {
        let text = self.state.text.borrow().clone();
        let markdown = if text.starts_with("probe") {
            probe(&self.state.path)
        } else if text.starts_with("spin") {
            let mut n = 0u64;
            loop {
                n = std::hint::black_box(n.wrapping_add(1));
            }
        } else if text.starts_with("trap") {
            panic!("asked to trap");
        } else if text.starts_with("changes") {
            self.changes.borrow().join("\n")
        } else if text.starts_with("refuse") {
            return Err("no hover here".into());
        } else {
            format!("options: {}", self.options)
        };
        Ok(Some(Hover {
            span: Some(Span { start: 0, end: 1 }),
            markdown,
        }))
    }

    fn definition(&self, _offset: u32) -> Result<Option<Location>, String> {
        let escape = self.state.text.borrow().starts_with("escape");
        Ok(Some(Location {
            path: if escape { "../outside.txt" } else { "b.txt" }.into(),
            offset: 0,
        }))
    }

    fn inlay_hints(&self, span: Span) -> Result<Vec<InlayHint>, String> {
        let hint = |offset, label: &str| InlayHint {
            offset,
            label: label.into(),
            kind: InlayHintKind::Type,
            tooltip: None,
        };
        Ok(vec![hint(1_000_000, "past the end"), hint(span.start, ": hint")])
    }

    fn semantic_tokens(&self, _span: Span) -> Result<Vec<Token>, String> {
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
        outcome("escape", fs::read("/workspace/../outside.txt").map(drop)),
        format!("env: {}\n", std::env::vars().count()),
    ]
    .concat()
}
