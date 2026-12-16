//! Language servers that plugins add, as [`plugin_protocol::calls`] describes them.
//!
//! Each server runs in an instance of its plugin on a thread of its own, which makes every call
//! into it, one at a time, in the order Tarkka asked. While nothing is asked, the thread calls the
//! server's `work` until it says it's done. The server can start threads of its own.
//!
//! A server sees three folders and nothing else:
//! - `/workspace`, the worktree, read-only.
//! - `/plugin`, the plugin's own folder, read-only, for data it ships with.
//! - `/data`, a folder of its own in the cache folder, which it can write, for indexes it keeps
//!   between runs. Its servers in every worktree share it.

use std::{
    collections::{HashMap, VecDeque},
    fs,
    num::NonZeroUsize,
    ops::Range,
    path::{Component as PathComponent, Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::{
    FutureExt,
    channel::{mpsc, oneshot},
    future,
};
use model::{
    Definition, Diagnostic, DiagnosticSeverity, FileEvent, Hover, InlayHint, InlayHintKind,
    LanguageGroup, LanguageSession, ProgressUpdate, Reply, ServerOption, ServerOptions,
    ServerProgress, ServerProvider, SessionFile, Stamped, Started, Starting, TokenRole, TokenSpan,
};
use plugin_protocol::{self as protocol, DocumentId, ServerId, calls, host};
use text::TextSnapshot;

use crate::{
    LanguageServer, Plugin,
    process::{self, HostCommand, Instance, Stop},
    wasm::{Mount, Sandbox},
};

/// The folder in the cache folder that holds each plugin's `/data`, in a folder named by its ID.
pub const DATA: &str = "plugin-data";
/// The folder in the cache folder that keeps plugins' modules compiled before.
pub(crate) const COMPILED: &str = "plugin-modules";
/// Where, in the folder Tarkka installs servers in, it keeps what it set up for sandboxes.
pub const SANDBOX: &str = "sandbox";
/// Versions of each file kept for diagnostics that arrive for one before the latest.
const VERSIONS_KEPT: usize = 8;

/// The language servers of the plugins installed.
#[derive(Debug, Default)]
pub struct PluginServers {
    servers: Vec<PluginServer>,
    /// How to start the process each server runs in.
    host: Option<HostCommand>,
}

#[derive(Clone, Debug)]
struct PluginServer {
    plugin: Arc<Plugin>,
    server: LanguageServer,
}

impl PluginServers {
    /// Starts each server's process with `host`, which no server can start without.
    pub fn set_host(&mut self, host: HostCommand) {
        self.host = Some(host);
    }

    /// Adds the servers of `plugins`, except any whose ID is taken, as by one in `taken`.
    /// Returns why each server was left out.
    pub fn add(&mut self, plugins: Vec<Plugin>, taken: &[&str]) -> Vec<anyhow::Error> {
        let mut problems = Vec::new();
        for plugin in plugins {
            let plugin = Arc::new(plugin);
            for server in &plugin.manifest.language_servers {
                let is_taken = taken.contains(&server.id.as_str())
                    || self
                        .servers
                        .iter()
                        .any(|other| other.server.id == server.id);
                if is_taken {
                    problems.push(anyhow!(
                        "{}'s language server {} is left out, as another server is called that",
                        plugin.manifest.name,
                        server.id
                    ));
                    continue;
                }
                self.servers.push(PluginServer {
                    plugin: plugin.clone(),
                    server: server.clone(),
                });
            }
        }
        problems
    }

    pub fn providers(&self) -> Vec<ServerProvider> {
        self.servers
            .iter()
            .map(|PluginServer { server, .. }| ServerProvider {
                id: server.id.clone(),
                label: server.name.clone(),
                languages: server.languages.clone(),
                group: LanguageGroup {
                    id: server.group.id.clone(),
                    name: server.group.name.clone(),
                },
                options: server
                    .options
                    .iter()
                    .map(|option| ServerOption {
                        key: option.key.clone(),
                        name: option.name.clone(),
                        description: option.description.clone(),
                        choices: option
                            .choices
                            .iter()
                            .map(|choice| (choice.value.clone(), choice.label.clone()))
                            .collect(),
                    })
                    .collect(),
            })
            .collect()
    }

    /// Whether `provider` is one of these servers.
    pub fn has(&self, provider: &str) -> bool {
        self.servers.iter().any(|found| found.server.id == provider)
    }

    /// Starts the server `provider` names for `worktree`. When there's a `folder` to keep things
    /// in, its `/data` is in [`DATA`] there, and its compiled module in [`COMPILED`]. Compiling a
    /// large module can take seconds, so starting happens on the server's own thread.
    pub fn start(
        &self,
        worktree: &Path,
        provider: &str,
        options: &ServerOptions,
        folder: Option<PathBuf>,
    ) -> Starting {
        let Some(found) = self
            .servers
            .iter()
            .find(|found| found.server.id == provider)
            .cloned()
        else {
            return future::ready(Err(anyhow!(
                "Tarkka doesn't know a language server called {provider}"
            )))
            .boxed();
        };
        let Some(host) = self.host.clone() else {
            return future::ready(Err(anyhow!("Tarkka can't start plugins here"))).boxed();
        };
        let worktree = worktree.to_path_buf();
        let options: Vec<_> = options
            .iter()
            .map(|(key, value)| protocol::OptionValue {
                key: key.clone(),
                value: value.clone(),
            })
            .collect();
        let (answer, answered) = oneshot::channel();
        let name = found.server.id.clone();
        let spawned = thread::Builder::new()
            .name(format!("{name} plugin"))
            .spawn(move || {
                match start(&host, &found, &worktree, folder.as_deref(), options) {
                    Ok((server, started, receiver, shared)) => {
                        // Tarkka stopped waiting, as when the language was turned off.
                        if answer.send(Ok(started)).is_ok() {
                            serve(server, &receiver, &shared);
                        }
                    }
                    Err(error) => {
                        answer.send(Err(error)).ok();
                    }
                }
            });
        if let Err(error) = spawned {
            return future::ready(Err(error.into())).boxed();
        }
        async move {
            answered
                .await
                .unwrap_or_else(|_| Err(anyhow!("{name} stopped starting")))
        }
        .boxed()
    }
}

/// A server that's started, and what its thread and session need.
type Ready = (Server, Started, std_mpsc::Receiver<Message>, Arc<Shared>);

/// Starts a process for `found`'s module, with `host`, and starts its server for `worktree` in it.
fn start(
    host: &HostCommand,
    found: &PluginServer,
    worktree: &Path,
    folder: Option<&Path>,
    options: Vec<protocol::OptionValue>,
) -> Result<Ready> {
    let PluginServer { plugin, server } = found;
    let mut mounts = vec![
        Mount {
            host: worktree.to_path_buf(),
            guest: "/workspace".into(),
            writable: false,
        },
        Mount {
            host: plugin.folder.clone(),
            guest: "/plugin".into(),
            writable: false,
        },
    ];
    if let Some(folder) = folder {
        let data = folder.join(DATA).join(&plugin.manifest.id);
        fs::create_dir_all(&data)
            .with_context(|| format!("Couldn't make {} for {}", data.display(), server.name))?;
        mounts.push(Mount {
            host: data,
            guest: "/data".into(),
            writable: true,
        });
    }
    let (stopped, stopped_receiver) = oneshot::channel();
    let (progress, progress_receiver) = mpsc::unbounded();
    let shared = Arc::new(Shared {
        running: AtomicBool::new(true),
        progress,
        state: Mutex::new(SharedState {
            files: HashMap::new(),
            stopped: Some(stopped),
        }),
    });
    let (sender, receiver) = std_mpsc::channel();
    let failed = sender.clone();
    let (mut instance, stop) = process::start(process::Start {
        host,
        id: &plugin.manifest.id,
        name: &plugin.manifest.name,
        module: &plugin.module(server),
        sandbox: Sandbox { mounts },
        // Each plugin's of its own, as a plugin's host may change them.
        compiled: folder.map(|folder| folder.join(COMPILED).join(&plugin.manifest.id)),
        sandbox_state: folder.map(|folder| folder.join(SANDBOX)),
        language: Some(shared.clone()),
        failed: Box::new(move |reason| {
            failed.send(Message::Failed(reason)).ok();
        }),
    })
    .with_context(|| format!("Couldn't start {}", server.name))?;
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let started = instance.call(calls::Start {
        id: server.id.clone(),
        options,
        threads: u32::try_from(threads).unwrap_or(u32::MAX),
    });
    let id = match started {
        Ok(Ok(id)) => id,
        // The plugin's own reason, which the notice shows as it is.
        Ok(Err(reason)) => {
            stop.stop();
            bail!(reason);
        }
        Err(error) => {
            stop.stop();
            return Err(error.context(format!("{} failed as it started", server.name)));
        }
    };
    let session = Arc::new(PluginSession {
        sender,
        stop: stop.clone(),
        shared: shared.clone(),
    });
    let started = Started {
        session,
        stopped: stopped_receiver,
        progress: progress_receiver,
    };
    let server = Server {
        instance,
        stop,
        id,
        documents: HashMap::new(),
    };
    Ok((server, started, receiver, shared))
}

/// What the server's thread is asked to do.
enum Message {
    Call(Call),
    /// One of the plugin's own threads failed.
    Failed(String),
    /// The session was dropped.
    Quit,
}

/// A call into the server. An error means the plugin failed, after which it can't be used.
type Call = Box<dyn FnOnce(&mut Server) -> Result<()> + Send>;

/// The instance a server runs in, with the documents open in it.
struct Server {
    instance: Instance,
    stop: Stop,
    id: ServerId,
    /// By path.
    documents: HashMap<String, DocumentId>,
}

/// Makes the calls `receiver` asks for, and the server's background work between them, until
/// the session is dropped or the server fails.
fn serve(mut server: Server, receiver: &std_mpsc::Receiver<Message>, shared: &Shared) {
    let mut working = true;
    let reason = loop {
        let message = if working {
            match receiver.try_recv() {
                Ok(message) => Some(message),
                Err(std_mpsc::TryRecvError::Empty) => None,
                Err(std_mpsc::TryRecvError::Disconnected) => break "It was closed.".to_owned(),
            }
        } else {
            match receiver.recv() {
                Ok(message) => Some(message),
                Err(_) => break "It was closed.".to_owned(),
            }
        };
        let result = match message {
            Some(Message::Quit) => break "It was closed.".to_owned(),
            Some(Message::Failed(reason)) => break format!("It failed: {reason}"),
            Some(Message::Call(call)) => {
                // A call can leave work to do, such as checking an edit.
                working = true;
                call(&mut server)
            }
            None => {
                let id = server.id;
                server
                    .instance
                    .call(calls::Work { server: id })
                    .map(|more| working = more)
            }
        };
        if let Err(error) = result {
            // A call fails when another of the plugin's threads did, which says why.
            let reason = server
                .instance
                .failure()
                .unwrap_or_else(|| format!("{error:#}"));
            break format!("It failed: {reason}");
        }
    };
    // Its other threads, and its process, stop with it.
    server.stop.stop();
    shared.stop(reason);
}

/// What a session's handles and its server's events share.
pub(crate) struct Shared {
    running: AtomicBool,
    state: Mutex<SharedState>,
    /// To the session's progress.
    progress: mpsc::UnboundedSender<ProgressUpdate>,
}

struct SharedState {
    /// By path.
    files: HashMap<String, OpenFile>,
    /// Taken when the server stops, or when its session's dropped so nothing reports it.
    stopped: Option<oneshot::Sender<String>>,
}

struct OpenFile {
    events: mpsc::UnboundedSender<FileEvent>,
    /// The latest revisions and their text, newest last.
    versions: VecDeque<(u64, TextSnapshot)>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, SharedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stop(&self, reason: String) {
        self.running.store(false, Ordering::Release);
        let mut state = self.state();
        if let Some(stopped) = state.stopped.take() {
            stopped.send(reason.clone()).ok();
        }
        for file in state.files.values() {
            file.events
                .unbounded_send(FileEvent::Stopped(reason.clone()))
                .ok();
        }
    }

    /// The server's diagnostics for an open file, from any of its threads.
    pub(crate) fn publish_diagnostics(&self, call: host::PublishDiagnostics) {
        let state = self.state();
        let Some(file) = state.files.get(&call.path) else {
            return;
        };
        // Diagnostics for a revision Tarkka no longer keeps are out of date anyway.
        let Some((_, text)) = file
            .versions
            .iter()
            .find(|(kept, _)| *kept == call.revision)
        else {
            return;
        };
        let value = call
            .diagnostics
            .into_iter()
            .filter_map(|diagnostic| {
                Some(Diagnostic {
                    range: span(text, diagnostic.span)?,
                    severity: match diagnostic.severity {
                        protocol::Severity::Error => DiagnosticSeverity::Error,
                        protocol::Severity::Warning => DiagnosticSeverity::Warning,
                        protocol::Severity::Information => DiagnosticSeverity::Information,
                        protocol::Severity::Hint => DiagnosticSeverity::Hint,
                    },
                    message: diagnostic.message,
                    source: diagnostic.source,
                })
            })
            .collect();
        file.events
            .unbounded_send(FileEvent::Diagnostics(Stamped {
                stamp: text.stamp().clone(),
                value,
            }))
            .ok();
    }

    /// The work `id` names, as it is now, or `None` when it's done.
    pub(crate) fn progress(&self, id: String, progress: Option<ServerProgress>) {
        self.progress
            .unbounded_send(ProgressUpdate { id, progress })
            .ok();
    }

    /// Hints and tokens the server gave before are out of date.
    pub(crate) fn refresh(&self) {
        for file in self.state().files.values() {
            file.events.unbounded_send(FileEvent::Refresh).ok();
        }
    }
}

/// `span` as a range of bytes in `text`, if it's one.
fn span(text: &TextSnapshot, span: protocol::Span) -> Option<Range<usize>> {
    let range = span.start as usize..span.end as usize;
    text::validate_range(text.rope(), &range).ok()?;
    Some(range)
}

/// `range` as a span, which it fits in as files Tarkka opens are under 4 GiB.
fn to_span(range: &Range<usize>) -> protocol::Span {
    protocol::Span {
        start: range.start as u32,
        end: range.end as u32,
    }
}

/// A running server, for one worktree.
struct PluginSession {
    sender: std_mpsc::Sender<Message>,
    stop: Stop,
    shared: Arc<Shared>,
}

impl Drop for PluginSession {
    fn drop(&mut self) {
        // Closing on purpose isn't news.
        self.shared.state().stopped = None;
        self.sender.send(Message::Quit).ok();
        // A call in progress could take a while, or never end.
        self.stop.stop();
    }
}

impl LanguageSession for PluginSession {
    fn open(
        &self,
        path: &Path,
        language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        if !self.is_running() {
            bail!("the server stopped");
        }
        let Some(key) = path.to_str().map(|path| path.replace('\\', "/")) else {
            bail!("{} isn't valid UTF-8", path.display());
        };
        let (events, receiver) = mpsc::unbounded();
        {
            let mut state = self.shared.state();
            if state.files.contains_key(&key) {
                bail!("{key} is open already");
            }
            state.files.insert(
                key.clone(),
                OpenFile {
                    events,
                    versions: VecDeque::from([(0, text.clone())]),
                },
            );
        }
        let (path, language, contents) =
            (key.clone(), language.to_owned(), text.rope().to_string());
        let call: Call = Box::new(move |server: &mut Server| {
            let opened = server.instance.call(calls::Open {
                server: server.id,
                path: path.clone(),
                language,
                text: contents,
            })?;
            match opened {
                Ok(document) => {
                    server.documents.insert(path, document);
                }
                Err(error) => eprintln!("Couldn't open {path} in a plugin's server: {error}"),
            }
            Ok(())
        });
        self.sender
            .send(Message::Call(call))
            .map_err(|_| anyhow!("the server stopped"))?;
        let file = PluginFile {
            path: key,
            revision: 0,
            latest: text,
            sender: self.sender.clone(),
            shared: self.shared.clone(),
        };
        Ok((Box::new(file), receiver))
    }

    fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    fn files_changed(&self, paths: Option<&[PathBuf]>) {
        let paths: Option<Vec<String>> = paths.map(|paths| {
            paths
                .iter()
                // A server can't be told about a file it couldn't open.
                .filter_map(|path| path.to_str().map(|path| path.replace('\\', "/")))
                .collect()
        });
        let call: Call = Box::new(move |server: &mut Server| {
            server.instance.call(calls::FilesChanged {
                server: server.id,
                paths,
            })
        });
        // A server that stopped has nothing to update.
        self.sender.send(Message::Call(call)).ok();
    }
}

/// A file open in a plugin's server.
struct PluginFile {
    path: String,
    revision: u64,
    latest: TextSnapshot,
    sender: std_mpsc::Sender<Message>,
    shared: Arc<Shared>,
}

impl PluginFile {
    /// Calls `call` with the document, or `None` if the server wouldn't open it.
    fn call(
        &self,
        call: impl FnOnce(&mut Instance, Option<DocumentId>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let path = self.path.clone();
        let boxed: Call = Box::new(move |server: &mut Server| {
            let document = server.documents.get(&path).copied();
            call(&mut server.instance, document)
        });
        self.sender
            .send(Message::Call(boxed))
            .map_err(|_| anyhow!("the server stopped"))
    }

    /// Asks the server about the latest text with `ask`, converting its answer with `convert`.
    fn ask<A: Send + 'static, T: Send + 'static>(
        &self,
        ask: impl FnOnce(&mut Instance, DocumentId) -> Result<Result<A, String>> + Send + 'static,
        convert: impl FnOnce(A, &TextSnapshot) -> T + Send + 'static,
    ) -> Reply<T> {
        let (answer, answered) = oneshot::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let text = self.latest.clone();
        let cancelled_call = cancelled.clone();
        let path = self.path.clone();
        let sent = self.call(move |instance, document| {
            if cancelled_call.load(Ordering::Acquire) {
                return Ok(());
            }
            let Some(document) = document else {
                answer
                    .send(Err(anyhow!("the server wouldn't open {path}")))
                    .ok();
                return Ok(());
            };
            let answered = ask(instance, document)?;
            answer
                .send(
                    answered
                        .map(|value| Stamped {
                            stamp: text.stamp().clone(),
                            value: convert(value, &text),
                        })
                        .map_err(|error| anyhow!("{error}")),
                )
                .ok();
            Ok(())
        });
        if let Err(error) = sent {
            return Reply::ready(Err(error));
        }
        Reply::new(answered, move || cancelled.store(true, Ordering::Release))
    }
}

impl Drop for PluginFile {
    fn drop(&mut self) {
        self.shared.state().files.remove(&self.path);
        let path = self.path.clone();
        let close: Call =
            Box::new(
                move |server: &mut Server| match server.documents.remove(&path) {
                    Some(document) => server.instance.call(calls::Close { document }),
                    None => Ok(()),
                },
            );
        self.sender.send(Message::Call(close)).ok();
    }
}

impl SessionFile for PluginFile {
    fn change(&mut self, text: TextSnapshot) -> Result<()> {
        self.revision += 1;
        let revision = self.revision;
        self.latest = text.clone();
        if let Some(file) = self.shared.state().files.get_mut(&self.path) {
            file.versions.push_back((revision, text.clone()));
            while file.versions.len() > VERSIONS_KEPT {
                file.versions.pop_front();
            }
        }
        let text = text.rope().to_string();
        self.call(move |instance, document| match document {
            Some(document) => instance.call(calls::Change {
                document,
                revision,
                text,
            }),
            None => Ok(()),
        })
    }

    fn saved(&mut self) -> Result<()> {
        self.call(|instance, document| match document {
            Some(document) => instance.call(calls::Saved { document }),
            None => Ok(()),
        })
    }

    fn hover(&self, offset: usize) -> Reply<Option<Hover>> {
        let offset = offset as u32;
        self.ask(
            move |instance, document| instance.call(calls::Hover { document, offset }),
            |hover: Option<protocol::Hover>, text| {
                hover.map(|hover| Hover {
                    range: hover.span.and_then(|found| span(text, found)),
                    markdown: hover.markdown,
                })
            },
        )
    }

    fn definition(&self, offset: usize) -> Reply<Option<Definition>> {
        let offset = offset as u32;
        self.ask(
            move |instance, document| instance.call(calls::Definition { document, offset }),
            |location: Option<protocol::Location>, _| {
                let location = location?;
                let path = PathBuf::from(&location.path);
                // A plugin can't send Tarkka outside the worktree.
                let inside = path.components().next().is_some()
                    && path
                        .components()
                        .all(|component| matches!(component, PathComponent::Normal(_)));
                inside.then_some(Definition {
                    path,
                    offset: location.offset as usize,
                })
            },
        )
    }

    fn inlay_hints(&self, range: Range<usize>) -> Reply<Vec<InlayHint>> {
        let span = to_span(&range);
        self.ask(
            move |instance, document| instance.call(calls::InlayHints { document, span }),
            |hints: Vec<protocol::InlayHint>, text| {
                let mut hints: Vec<_> = hints
                    .into_iter()
                    .filter_map(|hint| {
                        let offset = hint.offset as usize;
                        text::validate_range(text.rope(), &(offset..offset)).ok()?;
                        Some(InlayHint {
                            offset,
                            label: hint.label,
                            kind: match hint.kind {
                                protocol::InlayHintKind::Type => InlayHintKind::Type,
                                protocol::InlayHintKind::Parameter => InlayHintKind::Parameter,
                                protocol::InlayHintKind::Other => InlayHintKind::Other,
                            },
                            tooltip: hint.tooltip,
                        })
                    })
                    .collect();
                hints.sort_by_key(|hint| hint.offset);
                hints
            },
        )
    }

    fn semantic_tokens(&self, range: Range<usize>) -> Reply<Vec<TokenSpan>> {
        let span = to_span(&range);
        self.ask(
            move |instance, document| instance.call(calls::SemanticTokens { document, span }),
            move |tokens: Vec<protocol::Token>, text| {
                let rope = text.rope();
                // Only the lines asked about, whatever the server sends.
                let lines = |end: usize| rope.byte_to_line(end.min(rope.len_bytes()));
                let first = rope.line_to_byte(lines(range.start));
                let last = lines(range.end);
                let past = if last + 1 < rope.len_lines() {
                    rope.line_to_byte(last + 1)
                } else {
                    rope.len_bytes() + 1
                };
                let mut spans: Vec<_> = tokens
                    .into_iter()
                    .filter_map(|token| {
                        let bytes = token.span.start as usize..token.span.end as usize;
                        if bytes.start < first || bytes.start >= past {
                            return None;
                        }
                        TokenSpan::new(text, bytes, role(token.role)).ok()
                    })
                    .collect();
                spans.sort_by_key(|token| token.bytes().start);
                // Overlaps are a server's mistake, and the first of them wins.
                let mut end = 0;
                spans.retain(|token| {
                    let keep = token.bytes().start >= end;
                    if keep {
                        end = token.bytes().end;
                    }
                    keep
                });
                spans
            },
        )
    }
}

fn role(role: protocol::TokenRole) -> TokenRole {
    use protocol::TokenRole as Sent;
    match role {
        Sent::Keyword => TokenRole::Keyword,
        Sent::String => TokenRole::String,
        Sent::Number => TokenRole::Number,
        Sent::Comment => TokenRole::Comment,
        Sent::Type => TokenRole::Type,
        Sent::AbstractClass => TokenRole::AbstractClass,
        Sent::Interface => TokenRole::Interface,
        Sent::Enum => TokenRole::Enum,
        Sent::Function => TokenRole::Function,
        Sent::FunctionCall => TokenRole::FunctionCall,
        Sent::Method => TokenRole::Method,
        Sent::StaticMethod => TokenRole::StaticMethod,
        Sent::AbstractMethod => TokenRole::AbstractMethod,
        Sent::MethodCall => TokenRole::MethodCall,
        Sent::Variable => TokenRole::Variable,
        Sent::Parameter => TokenRole::Parameter,
        Sent::Property => TokenRole::Property,
        Sent::Constant => TokenRole::Constant,
        Sent::Annotation => TokenRole::Annotation,
        Sent::TypeParameter => TokenRole::TypeParameter,
        Sent::Operator => TokenRole::Operator,
        Sent::Plain => TokenRole::Plain,
        Sent::Tag => TokenRole::Tag,
        Sent::TagAttribute => TokenRole::TagAttribute,
        Sent::TagValue => TokenRole::TagValue,
        Sent::CapturedVariable => TokenRole::CapturedVariable,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use futures::executor::block_on;
    use text::{Rope, SourceId, SourceStamp};

    use super::*;
    use crate::fixtures::install_test_plugin;

    struct Fixture {
        servers: PluginServers,
        worktree: tempfile::TempDir,
        cache: tempfile::TempDir,
        _plugins: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let plugins = tempfile::tempdir().unwrap();
            install_test_plugin(plugins.path());
            let found = crate::discover(plugins.path());
            assert!(found.problems.is_empty(), "{:?}", found.problems);
            let mut servers = PluginServers::default();
            servers.set_host(crate::fixtures::host_command("fixtures::plugin_host"));
            assert!(servers.add(found.plugins, &[]).is_empty());
            Self {
                servers,
                worktree: tempfile::tempdir().unwrap(),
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

        fn start(&self) -> Started {
            self.start_with("deep").unwrap()
        }

        fn start_with(&self, depth: &str) -> Result<Started> {
            let options = ServerOptions::from([("depth".to_owned(), depth.to_owned())]);
            let folder = Some(self.cache.path().to_path_buf());
            block_on(
                self.servers
                    .start(self.worktree.path(), "test-server", &options, folder),
            )
        }
    }

    fn snapshot(source: &SourceId, revision: usize, text: &str) -> TextSnapshot {
        let stamp = SourceStamp {
            source: source.clone(),
            revision,
        };
        TextSnapshot::new(stamp, &Rope::from_str(text))
    }

    type Events = mpsc::UnboundedReceiver<FileEvent>;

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
        assert_eq!(provider.options[0].default_value(), "shallow");
    }

    #[test]
    fn a_server_named_like_another_is_left_out() {
        let fixture = Fixture::new();
        let found = crate::discover(fixture._plugins.path());
        let problems = PluginServers::default().add(found.plugins, &["test-server"]);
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

    #[test]
    fn a_server_hears_files_may_have_changed() {
        let fixture = Fixture::new();
        let Started { session, .. } = fixture.start();
        session.files_changed(None);
        session.files_changed(Some(&[PathBuf::from("src").join("a.rs"), "b.rs".into()]));
        let text = snapshot(&SourceId::default(), 0, "changes");
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        let hover = block_on(file.hover(0)).unwrap().value.unwrap();
        assert_eq!(hover.markdown, "any\nsrc/a.rs,b.rs");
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
        let Started {
            session,
            mut progress,
            ..
        } = fixture.start();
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
        assert!(fixture.cache.path().join(DATA).join("test-plugin").is_dir());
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
        assert_eq!(
            definition,
            Definition {
                path: "b.txt".into(),
                offset: 0
            }
        );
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
                "escape: error",
                "env: 0",
            ]
        );
        assert!(!fixture.worktree.path().join("new.txt").exists());
    }

    #[test]
    fn a_definition_outside_the_worktree_is_dropped() {
        let fixture = Fixture::new();
        let Started { session, .. } = fixture.start();
        let text = snapshot(&SourceId::default(), 0, "escape");
        let (file, _events) = open(session.as_ref(), "src/main.rs", &text);
        assert_eq!(block_on(file.definition(0)).unwrap().value, None);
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
        let (unopened, _events) =
            open(session.as_ref(), "unopenable.rs", &snapshot(&source, 0, ""));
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
        let compiled = fixture.cache.path().join(COMPILED).join("test-plugin");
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
}
