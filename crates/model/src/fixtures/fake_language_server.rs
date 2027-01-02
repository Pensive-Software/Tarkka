//! A language server backend that answers by reading the text it's given, so mocks, tests and
//! the demo show diagnostics, hints and hovers with no server installed.
//!
//! It knows a little Rust: `todo!` is a warning, names in [`UNRESOLVED`] are errors, a `let`
//! bound to a literal or a few common calls gets a type, an argument to a function declared in
//! the file gets its parameter's name, and a function or constant declared in the file has a
//! hover with its signature and doc comment, and is where a name of it is defined. Outside
//! comments, every word that names a function or constant declared in the file, a function's
//! first parameter or a `let` binding is colored as one.
//!
//! It also offers two Java servers, so Settings shows a language with a choice of servers and a
//! server with options. They answer the same way, and in a Java file, `Object` is defined in
//! [`supplied_object`], which every server supplies.
//!
//! An action on any item it shows in the title bar settles them all, so they go.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Result, anyhow, bail};
use futures::{
    FutureExt,
    channel::{mpsc, oneshot},
    future::{self, BoxFuture},
};
use text::TextSnapshot;

use crate::{
    DefinedIn, Definition, Diagnostic, DiagnosticSeverity, FileEvent, FixtureGap, Hover, InlayHint,
    InlayHintKind, ItemsSender, LanguageGroup, LanguageServerBackend, LanguageSession, OptionKind,
    ProgressSender, Reply, ServerOption, ServerOptions, ServerProvider, SessionFile, Stamped,
    Started, Starting, SuppliedFile, TokenRole, TokenSpan, Workspace, fixtures::reading::UNCHANGED,
    items_channel,
};

/// Its Rust server's provider ID.
pub const FAKE_SERVER: &str = "sample-rust-analyzer";

/// Its Java servers' provider IDs, the default first. Only the second has options.
pub const FAKE_JAVA_SERVERS: [&str; 2] = ["sample-jdtls", "sample-java-next"];

/// The file its servers supply, where Java's `Object` is defined.
pub fn supplied_object() -> SuppliedFile {
    SuppliedFile {
        id: "jdk-21/java.base/java/lang/Object".into(),
        name: "Object.java".into(),
        from: "java.base, JDK 21".into(),
    }
}

/// The text of [`supplied_object`].
const OBJECT: &str = include_str!("Object.java");

/// Names it reports as unresolved, as a misspelling would be.
const UNRESOLVED: &[&str] = &["nme"];

#[derive(Debug, Default)]
pub struct FakeLanguageServers;

impl LanguageServerBackend for FakeLanguageServers {
    fn providers(&self) -> Vec<ServerProvider> {
        let group = |id: &str, name: &str| LanguageGroup {
            id: id.into(),
            name: name.into(),
        };
        let java = group("java", "Java");
        let [jdtls, java_next] = FAKE_JAVA_SERVERS;
        vec![
            ServerProvider {
                id: FAKE_SERVER.into(),
                label: "rust-analyzer".into(),
                languages: vec!["rust".into()],
                group: group("rust", "Rust"),
                options: Vec::new(),
                revision: String::new(),
            },
            ServerProvider {
                id: jdtls.into(),
                label: "jdtls".into(),
                languages: vec!["java".into()],
                group: java.clone(),
                options: Vec::new(),
                revision: String::new(),
            },
            ServerProvider {
                id: java_next.into(),
                label: "java-next".into(),
                languages: vec!["java".into()],
                group: java,
                options: vec![ServerOption {
                    key: "indexing".into(),
                    name: "Indexing".into(),
                    description: "Light reads the files you open and what they import. Full \
                                  reads the whole worktree, which takes longer the first time"
                        .into(),
                    kind: OptionKind::Choice(vec![
                        ("light".into(), "Light".into()),
                        ("full".into(), "Full".into()),
                    ]),
                }],
                revision: String::new(),
            },
        ]
    }

    fn start(
        &self,
        _workspace: Workspace<'_>,
        provider: &str,
        _options: &ServerOptions,
        _progress: ProgressSender,
    ) -> Starting {
        if provider != FAKE_SERVER && !FAKE_JAVA_SERVERS.contains(&provider) {
            return future::ready(Err(FixtureGap(format!(
                "FakeLanguageServers has no server called {provider}"
            ))
            .into()))
            .boxed();
        }
        // It never stops, so the sender goes with the session.
        let (stop, stopped) = oneshot::channel();
        let (show, items) = items_channel();
        future::ready(Ok(Started {
            session: Arc::new(FakeSession {
                open: Arc::default(),
                show: Mutex::new(show),
                _stop: Mutex::new(Some(stop)),
            }),
            stopped,
            items,
        }))
        .boxed()
    }

    /// Nothing is put there, as [`super::FakeGit`] writes no files.
    fn checkouts(&self, _worktree: &Path) -> Result<PathBuf> {
        Ok("/sample/pull-requests".into())
    }
}

/// The files open in a session.
type OpenFiles = Arc<Mutex<HashSet<DefinedIn>>>;

struct FakeSession {
    open: OpenFiles,
    show: Mutex<ItemsSender>,
    _stop: Mutex<Option<oneshot::Sender<String>>>,
}

impl FakeSession {
    fn open_file(
        &self,
        file: DefinedIn,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        if !self.open.lock().unwrap().insert(file.clone()) {
            bail!("{file:?} is already open");
        }
        let (events, receiver) = mpsc::unbounded();
        let file = FakeFile {
            file,
            open: self.open.clone(),
            text,
            events,
        };
        file.publish();
        Ok((Box::new(file), receiver))
    }
}

impl LanguageSession for FakeSession {
    fn open(
        &self,
        path: &Path,
        _language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        self.open_file(DefinedIn::Worktree(path.to_path_buf()), text)
    }

    fn open_supplied(
        &self,
        file: &SuppliedFile,
        _language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        self.open_file(DefinedIn::Supplied(file.clone()), text)
    }

    fn supplied_text(&self, file: &SuppliedFile) -> BoxFuture<'static, Result<String>> {
        let text = if *file == supplied_object() {
            Ok(OBJECT.to_owned())
        } else {
            Err(anyhow!("there's no {} here", file.name))
        };
        future::ready(text).boxed()
    }

    fn is_running(&self) -> bool {
        true
    }

    fn act_on_item(&self, _item: &str, _action: &str) {
        self.show.lock().unwrap().send(Vec::new());
    }
}

struct FakeFile {
    file: DefinedIn,
    open: OpenFiles,
    text: TextSnapshot,
    events: mpsc::UnboundedSender<FileEvent>,
}

impl Drop for FakeFile {
    fn drop(&mut self) {
        self.open.lock().unwrap().remove(&self.file);
    }
}

impl FakeFile {
    fn publish(&self) {
        if let DefinedIn::Supplied(_) = self.file {
            return;
        }
        let diagnostics = diagnostics(&self.text.rope().to_string());
        self.events
            .unbounded_send(FileEvent::Diagnostics(self.stamped(diagnostics)))
            .ok();
    }

    fn stamped<T>(&self, value: T) -> Stamped<T> {
        Stamped {
            stamp: self.text.stamp().clone(),
            value,
        }
    }
}

impl SessionFile for FakeFile {
    fn change(&mut self, text: TextSnapshot) -> Result<()> {
        self.text = text;
        self.publish();
        Ok(())
    }

    fn saved(&mut self) -> Result<()> {
        Ok(())
    }

    fn hover(&self, offset: usize) -> Reply<Option<Hover>> {
        let text = self.text.rope().to_string();
        Reply::ready(Ok(self.stamped(hover(&self.file, &text, offset))))
    }

    fn definition(&self, offset: usize) -> Reply<Option<Definition>> {
        let text = self.text.rope().to_string();
        Reply::ready(Ok(self.stamped(definition(&self.file, &text, offset))))
    }

    fn inlay_hints(&self, range: Range<usize>) -> Reply<Vec<InlayHint>> {
        let text = self.text.rope().to_string();
        let hints = inlay_hints(&text)
            .into_iter()
            .filter(|hint| range.contains(&hint.offset) || range.end == hint.offset)
            .collect();
        Reply::ready(Ok(self.stamped(hints)))
    }

    fn semantic_tokens(&self, range: Range<usize>) -> Reply<Vec<TokenSpan>> {
        let rope = self.text.rope();
        let (Ok(first), Ok(last)) = (
            rope.try_byte_to_line(range.start),
            rope.try_byte_to_line(range.end),
        ) else {
            return Reply::ready(Err(anyhow!("the range isn't in the text")));
        };
        let spans = semantic_tokens(&rope.to_string())
            .into_iter()
            .filter(|(bytes, _)| (first..=last).contains(&rope.byte_to_line(bytes.start)))
            .filter_map(|(bytes, role)| TokenSpan::new(&self.text, bytes, role).ok())
            .collect();
        Reply::ready(Ok(self.stamped(spans)))
    }
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Each whole-word occurrence of `word`.
fn occurrences<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(word)
        .map(|(at, _)| at)
        .filter(move |&at| {
            let before = text.as_bytes()[..at]
                .last()
                .is_none_or(|&byte| !is_ident(byte));
            let after = text.as_bytes()[at + word.len()..]
                .first()
                .is_none_or(|&byte| !is_ident(byte));
            before && after
        })
}

fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut found: Vec<_> = text
        .match_indices("todo!")
        .map(|(at, matched)| Diagnostic {
            range: at..at + matched.len(),
            severity: DiagnosticSeverity::Warning,
            message: "not yet implemented".into(),
            source: Some("clippy".into()),
        })
        .collect();
    for name in UNRESOLVED {
        found.extend(occurrences(text, name).map(|at| Diagnostic {
            range: at..at + name.len(),
            severity: DiagnosticSeverity::Error,
            message: format!("cannot find value `{name}` in this scope"),
            source: Some("rustc".into()),
        }));
    }
    found.sort_by_key(|diagnostic| diagnostic.range.start);
    found
}

/// Each function's name and its first parameter's, from `fn name(param: ...`.
fn functions(text: &str) -> Vec<(&str, &str)> {
    text.match_indices("fn ")
        .filter_map(|(at, _)| {
            let rest = &text[at + 3..];
            let (name, rest) = rest.split_once('(')?;
            let (param, _) = rest.split_once(':')?;
            let valid = |word: &str| !word.is_empty() && word.bytes().all(is_ident);
            (valid(name) && valid(param.trim())).then(|| (name, param.trim()))
        })
        .collect()
}

fn inlay_hints(text: &str) -> Vec<InlayHint> {
    let mut hints = Vec::new();
    for (at, _) in text.match_indices("let ") {
        let rest = &text[at + 4..];
        let name_len = rest.bytes().take_while(|&byte| is_ident(byte)).count();
        let Some(value) = rest[name_len..].strip_prefix(" = ") else {
            continue;
        };
        let value = value.lines().next().unwrap_or_default();
        let inferred = if value.starts_with('"') {
            Some("&str".to_owned())
        } else if value.starts_with(|first: char| first.is_ascii_digit()) {
            Some("i32".into())
        } else if value.starts_with("format!(") {
            Some("String".into())
        } else if value.starts_with("vec![\"") {
            Some("Vec<&str>".into())
        } else if value.ends_with(".count();") || value.ends_with(".len();") {
            Some("usize".into())
        } else {
            value
                .split_once(".collect::<")
                .and_then(|(_, rest)| rest.split_once(">()"))
                .map(|(collected, _)| collected.into())
        };
        if let Some(inferred) = inferred {
            hints.push(InlayHint {
                offset: at + 4 + name_len,
                label: format!(": {inferred}"),
                kind: InlayHintKind::Type,
                tooltip: None,
            });
        }
    }
    for (function, param) in functions(text) {
        let call = format!("{function}(");
        for at in occurrences(text, function) {
            let declared = text[..at].ends_with("fn ");
            let argument = at + call.len();
            if declared || !text[at..].starts_with(&call) || text[argument..].starts_with(param) {
                continue;
            }
            hints.push(InlayHint {
                offset: argument,
                label: format!("{param}: "),
                kind: InlayHintKind::Parameter,
                tooltip: None,
            });
        }
    }
    hints.sort_by_key(|hint| hint.offset);
    hints
}

/// Each word outside comments naming a function or constant declared in the file, a function's
/// first parameter or a `let` binding, in order. A function is declared where `fn` comes before
/// it, and called everywhere else.
fn semantic_tokens(text: &str) -> Vec<(Range<usize>, TokenRole)> {
    let mut found = Vec::new();
    let mut name = |word: &str, role: TokenRole| {
        found.extend(occurrences(text, word).filter_map(|at| {
            let line_start = text[..at].rfind('\n').map_or(0, |end| end + 1);
            if text[line_start..at].contains("//") {
                return None;
            }
            let role = match role {
                TokenRole::Function if !text[..at].ends_with("fn ") => TokenRole::FunctionCall,
                role => role,
            };
            Some((at..at + word.len(), role))
        }));
    };
    for (function, param) in functions(text) {
        name(function, TokenRole::Function);
        name(param, TokenRole::Parameter);
    }
    for (keyword, role) in [
        ("let ", TokenRole::Variable),
        ("const ", TokenRole::Constant),
    ] {
        for (at, _) in text.match_indices(keyword) {
            let rest = &text[at + keyword.len()..];
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let length = rest.bytes().take_while(|&byte| is_ident(byte)).count();
            if length > 0 {
                name(&rest[..length], role);
            }
        }
    }
    found.sort_by_key(|(bytes, _)| bytes.start);
    found.dedup_by_key(|(bytes, _)| bytes.start);
    found
}

fn word_at(text: &str, offset: usize) -> Range<usize> {
    let bytes = text.as_bytes();
    let start = bytes[..offset]
        .iter()
        .rposition(|&byte| !is_ident(byte))
        .map_or(0, |at| at + 1);
    let end = offset
        + bytes[offset..]
            .iter()
            .take_while(|&&byte| is_ident(byte))
            .count();
    start..end
}

/// Whether `word` in `file` is Java's `Object`.
fn is_object(file: &DefinedIn, word: &str) -> bool {
    let is_java = match file {
        DefinedIn::Worktree(path) => path.extension().is_some_and(|it| it == "java"),
        DefinedIn::Supplied(_) => true,
    };
    is_java && word == "Object"
}

/// The word at `offset`, and where the function or constant it names is declared in `text`.
fn declaration(text: &str, offset: usize) -> Option<(Range<usize>, usize)> {
    let Range { start, end } = word_at(text, offset);
    let word = &text[start..end];
    if word.is_empty() {
        return None;
    }
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let declared = line.trim_start().trim_start_matches("pub ");
        for (keyword, after) in [("fn ", "("), ("const ", ":")] {
            if let Some(rest) = declared.strip_prefix(keyword)
                && rest
                    .strip_prefix(word)
                    .is_some_and(|rest| rest.starts_with(after))
            {
                return Some((start..end, line_start + line.len() - rest.len()));
            }
        }
        line_start += line.len();
    }
    None
}

fn definition(file: &DefinedIn, text: &str, offset: usize) -> Option<Definition> {
    if is_object(file, &text[word_at(text, offset)]) {
        let declared = OBJECT.find("class Object").expect("it's declared") + "class ".len();
        return Some(Definition {
            file: DefinedIn::Supplied(supplied_object()),
            offset: declared,
        });
    }
    let (elsewhere, its_text) = UNCHANGED;
    if text[word_at(text, offset)] == *"Platform" && !text.contains("struct Platform") {
        let declared = its_text.find("Platform {").expect("it's declared");
        return Some(Definition::at(elsewhere, declared));
    }
    let (_, declared) = declaration(text, offset)?;
    Some(Definition {
        file: file.clone(),
        offset: declared,
    })
}

fn hover(file: &DefinedIn, text: &str, offset: usize) -> Option<Hover> {
    let word = word_at(text, offset);
    if is_object(file, &text[word.clone()]) {
        return Some(Hover {
            range: Some(word),
            markdown: "```java\npublic class Object\n```\n\nThe root of every class".into(),
        });
    }
    let (word, declared) = declaration(text, offset)?;
    let line_start = text[..declared].rfind('\n').map_or(0, |at| at + 1);
    let line = text[line_start..].lines().next().unwrap_or_default();
    let signature = line
        .trim()
        .trim_end_matches('{')
        .trim_end_matches(';')
        .trim_end();
    let docs: Vec<&str> = text[..line_start]
        .lines()
        .rev()
        .map_while(|line| line.trim().strip_prefix("///"))
        .map(str::trim)
        .collect();
    let mut markdown = format!("```rust\n{signature}\n```");
    if !docs.is_empty() {
        let docs: Vec<&str> = docs.into_iter().rev().collect();
        markdown.push_str("\n\n");
        markdown.push_str(&docs.join("\n"));
    }
    Some(Hover {
        range: Some(word),
        markdown,
    })
}

#[cfg(test)]
mod tests;
