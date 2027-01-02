//! Language servers that plugins add, as [`plugin_protocol::calls`] describes them.
//!
//! Each server runs in an instance of its plugin on a thread of its own, which makes every call
//! into it, one at a time, in the order Tarkka asked. While nothing is asked, the thread calls the
//! server's `work` until it says it's done. The server can start threads of its own.
//!
//! A server sees four folders and nothing else:
//! - `/workspace`, the worktree, read-only.
//! - `/plugin`, the plugin's own folder, read-only, for data it ships with.
//! - `/data`, a folder of its own in the cache folder, which it can write, for indexes it keeps
//!   between runs. Its servers in every worktree share it.
//! - `/worktree-data`, another it can write, which only this worktree's servers share, and which
//!   goes once the worktree does.
//!
//! With the `build-tools` permission, it also sees three folders in `/build`, read-only, with what
//! the worktree's builds made, as [`plugin_protocol::build_folder`] says.
//!
//! That's so in and out of a sandbox. A server of a plugin that comes with Tarkka, or that the user
//! trusts, runs in none for the user's own worktrees, and nor do the builds it asks for, as
//! [`Workspace::sandboxed`] says. Any other plugin's always runs in one.
//!
//! And, read-only, the folders of each kind its manifest asks for that [`Places::find`] finds,
//! unless the user turned the kind off, and what the user chose for its options that's outside the
//! worktree, as [`crate::chosen`] says.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    fmt::Debug,
    fs,
    num::NonZeroUsize,
    ops::Range,
    path::{Component as PathComponent, Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::{
    FutureExt,
    channel::{mpsc, oneshot},
    future::{self, BoxFuture},
};
use model::{
    DefinedIn, Definition, Diagnostic, DiagnosticSeverity, FileEvent, FoldersOff, FoundFolder,
    Hover, InlayHint, InlayHintKind, ItemAction, ItemIcon, ItemTone, ItemsSender, LanguageGroup,
    LanguageSession, PluginFolder, PluginPermission, PluginSource, PluginSummary, ProgressSender,
    ProgressUpdate, Reply, ServerItem, ServerOption, ServerOptions, ServerProgress, ServerProvider,
    SessionFile, SetupProgress, Stamped, Started, Starting, SuppliedFile, TokenRole, TokenSpan,
    Trusted, Workspace,
};
use plugin_protocol::{self as protocol, DocumentId, FileRef, ServerId, calls, host};
use sandbox::folders::{prune, record};
use text::{Rope, TextSnapshot};

use crate::{
    FolderKind, FolderRequest, LanguageServer, OptionKind, PermissionKind, Plugin,
    build::{Builds, ListFiles, Tools, WorktreeBuilds},
    cache, chosen,
    download::{Downloads, Fetch, Https},
    folders::Places,
    install::{self, Held},
    process::{self, HostCommand, Instance, Stop},
    wasm::{Mount, Sandbox},
    watch::{self, Watch},
};

/// What starts the IDs of the work a plugin reports.
pub(crate) const PLUGIN_PROGRESS: &str = "plugin:";
/// Versions of each file kept for diagnostics that arrive for one before the latest.
const VERSIONS_KEPT: usize = 8;
/// The longest name a file a plugin supplies can have, in bytes, which is a file system's.
const MAX_NAME: usize = 255;
/// How much is shown of where a file a plugin supplies is from, in characters.
const MAX_FROM: usize = 100;

/// The language servers of the plugins installed.
#[derive(Clone, Default)]
pub struct PluginServers {
    plugins: Vec<Arc<Plugin>>,
    servers: Vec<PluginServer>,
    /// How to start the process each server runs in.
    host: Option<HostCommand>,
    /// The kinds of folder the user turned off, by plugin ID, once Settings has said. Until
    /// then no folder is lent, as one the user turned off might be.
    folders_off: Option<BTreeSet<(String, FolderKind)>>,
    /// Where folders are looked for, when not this machine's own places.
    places: Option<Places>,
    /// The plugins the user trusts, by ID and fingerprint, once Settings has said. Until then
    /// only those bundled with Tarkka have the permissions they ask for.
    trusted: Option<Trusted>,
    /// What downloads files for plugins, made once one is first started.
    fetch: OnceLock<Arc<dyn Fetch>>,
    /// Lists a worktree's files, without which no build runs.
    files: Option<ListFiles>,
}

impl Debug for PluginServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginServers")
            .field("plugins", &self.plugins)
            .field("servers", &self.servers)
            .finish_non_exhaustive()
    }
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

    /// Lists a worktree's files with `files`, to run its build on a copy of them. Without it, no
    /// plugin can run one.
    pub fn set_files(&mut self, files: ListFiles) {
        self.files = Some(files);
    }

    /// Offers the servers of `plugins`, instead of any it did, except those whose ID is taken, as
    /// by one in `taken`. Returns why each server was left out. A server already running keeps
    /// going.
    pub fn replace(&mut self, plugins: Vec<Plugin>, taken: &[&str]) -> Vec<anyhow::Error> {
        self.plugins.clear();
        self.servers.clear();
        let mut problems = Vec::new();
        for plugin in plugins {
            let plugin = Arc::new(plugin);
            self.plugins.push(plugin.clone());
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
            .map(|PluginServer { plugin, server }| ServerProvider {
                id: server.id.clone(),
                label: server.name.clone(),
                languages: server.languages.clone(),
                revision: plugin.revision.clone(),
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
                        kind: match option.kind {
                            OptionKind::Choice => model::OptionKind::Choice(
                                (option.choices.iter())
                                    .map(|choice| (choice.value.clone(), choice.label.clone()))
                                    .collect(),
                            ),
                            OptionKind::Jdk => model::OptionKind::Jdk,
                            OptionKind::Strings => model::OptionKind::Strings,
                            OptionKind::Paths => model::OptionKind::Paths,
                        },
                    })
                    .collect(),
            })
            .collect()
    }

    /// The plugins added, with the folders of each kind they ask for that are on this machine.
    /// Looking for those reads the disk.
    pub fn plugins(&self) -> Vec<PluginSummary> {
        let places = self.places();
        (self.plugins.iter())
            .map(|plugin| {
                let manifest = &plugin.manifest;
                PluginSummary {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    description: manifest.description.clone(),
                    source: if plugin.bundled {
                        PluginSource::Bundled
                    } else {
                        PluginSource::Installed
                    },
                    has_local_copy: false,
                    servers: (self.servers.iter())
                        .filter(|server| server.plugin.manifest.id == manifest.id)
                        .map(|server| server.server.id.clone())
                        .collect(),
                    folders: (manifest.folders.iter())
                        .map(|folder| PluginFolder {
                            kind: folder.kind.key().to_owned(),
                            label: folder.kind.label().to_owned(),
                            why: folder.why.clone(),
                            found: (places.find(folder.kind).into_iter())
                                .map(|found| FoundFolder {
                                    name: found.name,
                                    path: found.path,
                                })
                                .collect(),
                        })
                        .collect(),
                    permissions: (manifest.permissions.iter())
                        .map(|permission| PluginPermission {
                            kind: permission.kind.key().to_owned(),
                            label: permission.kind.label().to_owned(),
                            why: permission.why.clone(),
                        })
                        .collect(),
                    fingerprint: plugin.fingerprint.clone(),
                }
            })
            .collect()
    }

    /// Lends no folder of the kinds `off` names to servers that start from now on. A kind it
    /// doesn't know is left out. Until it's first called, no folder is lent at all.
    pub fn set_folders_off(&mut self, off: &FoldersOff) {
        self.folders_off = Some(
            (off.iter())
                .filter_map(|(plugin, key)| {
                    let kind = FolderKind::ALL.into_iter().find(|kind| kind.key() == key)?;
                    Some((plugin.clone(), kind))
                })
                .collect(),
        );
    }

    /// Grants the permissions they ask for to the plugins `trusted` names, by ID and
    /// fingerprint, for servers that start from now on.
    pub fn set_trusted(&mut self, trusted: Trusted) {
        self.trusted = Some(trusted);
    }

    /// Downloads files for plugins with `fetch`, rather than over HTTPS, as tests do.
    #[cfg(test)]
    pub(crate) fn set_fetch(&mut self, fetch: Arc<dyn Fetch>) {
        self.fetch = OnceLock::from(fetch);
    }

    /// Whether `plugin` comes with Tarkka, or the user has said they trust it. It's `None` until
    /// Settings says which they do.
    fn trusts(&self, plugin: &Plugin) -> Option<bool> {
        if plugin.bundled {
            return Some(true);
        }
        let key = (plugin.manifest.id.clone(), plugin.fingerprint.clone());
        (self.trusted.as_ref()).map(|trusted| trusted.contains(&key))
    }

    /// Each permission `plugin` asks for, and why it's withheld, if it is, in whole sentences
    /// the server shows the user as they are.
    fn permissions(&self, plugin: &Plugin) -> Vec<(PermissionKind, Option<String>)> {
        let name = &plugin.manifest.name;
        let trusts = self.trusts(plugin);
        let withheld = |kind: PermissionKind| {
            let label = kind.label();
            let does = label[..1].to_lowercase() + &label[1..];
            match trusts {
                Some(true) => None,
                Some(false) => Some(format!(
                    "{name} may not {does}, as Tarkka doesn't trust it. To trust it, turn on \
                     Trusted on its page in Settings > Plugins. Its servers that start after \
                     that may."
                )),
                // Settings says once it has found the plugins, which can take a moment as Tarkka
                // starts.
                None => Some(format!(
                    "{name} may not {does} yet, as Tarkka hadn't read whether you trust it when \
                     this server started. Its servers that start from now on will know."
                )),
            }
        };
        (plugin.manifest.permissions.iter())
            .map(|permission| (permission.kind, withheld(permission.kind)))
            .collect()
    }

    fn places(&self) -> Places {
        self.places.clone().unwrap_or_else(Places::from_env)
    }

    /// Whether `provider` is one of these servers.
    pub fn has(&self, provider: &str) -> bool {
        self.servers.iter().any(|found| found.server.id == provider)
    }

    /// Starts the server `provider` names for `workspace`, telling `progress` about the work it
    /// does. Only a trusted plugin's runs outside a sandbox when the workspace lets it. When
    /// there's a `cache` folder, its folders and its compiled module are kept there, as
    /// [`crate::cache`] says. Compiling a large module can take seconds, so starting happens on the
    /// server's own thread.
    pub fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        options: &ServerOptions,
        cache: Option<PathBuf>,
        progress: ProgressSender,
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
        let worktree = workspace.folder.to_path_buf();
        let sandboxed = workspace.sandboxed || self.trusts(&found.plugin) != Some(true);
        let id = &found.plugin.manifest.id;
        let (folders_on, folders_off): (Vec<_>, Vec<_>) = match &self.folders_off {
            Some(off) => (found.plugin.manifest.folders.iter())
                .cloned()
                .partition(|folder| !off.contains(&(id.clone(), folder.kind))),
            // Settings says which are off once it has found them all, which can take a moment
            // as Tarkka starts.
            None => (Vec::new(), Vec::new()),
        };
        let places = self.places();
        let reads_repository = (self.folders_off.as_ref())
            .is_some_and(|off| !off.contains(&(id.clone(), FolderKind::MavenRepository)));
        let permissions = self.permissions(&found.plugin);
        let granted = |wanted: PermissionKind| {
            (permissions.iter()).any(|(kind, withheld)| *kind == wanted && withheld.is_none())
        };
        let network = granted(PermissionKind::Network);
        let files = (self.files.clone()).filter(|_| granted(PermissionKind::BuildTools));
        let fetch = (self.fetch)
            .get_or_init(|| Arc::new(Https::default()))
            .clone();
        let downloads = Downloads::new(network, fetch);
        let options = options.clone();
        let (answer, answered) = oneshot::channel();
        let abandoned = process::Abandon::default();
        let waiting = abandoned.waiting();
        let name = found.server.id.clone();
        let spawned = thread::Builder::new()
            .name(format!("{name} plugin"))
            .spawn(move || {
                let lent = lend(&places, &folders_on, &folders_off);
                let home = places.home.clone();
                let builds = files.map(|files| (files, places, reads_repository));
                let asked = Asked {
                    sandboxed,
                    lent,
                    home,
                    options,
                    permissions,
                    downloads,
                    builds,
                    progress,
                    abandoned: abandoned.clone(),
                };
                let started = start(&host, &found, &worktree, cache.as_deref(), asked);
                abandoned.release();
                match started {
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
            // Dropped while the server starts, as when its language is turned off, it stops it.
            let started = answered
                .await
                .unwrap_or_else(|_| Err(anyhow!("{name} stopped starting")));
            waiting.over();
            started
        }
        .boxed()
    }
}

/// Removes what's kept in `folders` for worktrees and repositories that are gone, which can take
/// a while, on a thread of its own.
pub(crate) fn prune_later(folders: Vec<PathBuf>) {
    thread::Builder::new()
        .name("plugin folders cleanup".into())
        .spawn(move || folders.iter().for_each(|folders| prune(folders)))
        .ok();
}

/// What a server is started with, beyond its plugin and worktree.
struct Asked {
    /// Whether it and its builds run in sandboxes.
    sandboxed: bool,
    /// The folders lent to it.
    lent: Lent,
    /// The user's home folder.
    home: Option<PathBuf>,
    options: ServerOptions,
    /// Each permission its plugin asks for, and why it's withheld, if it is.
    permissions: Vec<(PermissionKind, Option<String>)>,
    /// Whether it may download files, and how.
    downloads: Downloads,
    /// What running its worktree's build needs, if it may, and whether that may read the user's
    /// Maven repository, which it may unless the user turned that folder off for the plugin.
    builds: Option<(ListFiles, Places, bool)>,
    /// Where the work it reports goes.
    progress: ProgressSender,
    /// Stops it if nothing waits for it any more.
    abandoned: process::Abandon,
}

/// A server that's started, and what its thread and session need.
type Ready = (Server, Started, std_mpsc::Receiver<Message>, Arc<Shared>);

/// Starts a process for `found`'s module, with `host`, and starts its server for `worktree` in it,
/// as `asked` says.
fn start(
    host: &HostCommand,
    found: &PluginServer,
    worktree: &Path,
    cache: Option<&Path>,
    asked: Asked,
) -> Result<Ready> {
    let Asked {
        sandboxed,
        mut lent,
        home,
        options,
        permissions,
        downloads,
        builds,
        progress,
        abandoned,
    } = asked;
    let PluginServer { plugin, server } = found;
    let sandbox_state = cache.map(|cache| cache::sandbox(&cache::servers(cache)));
    let kept = cache.map(|cache| cache::plugins(cache, sandboxed));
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
    if let Some(kept) = &kept {
        let data = cache::data(kept, &plugin.key());
        fs::create_dir_all(&data)
            .with_context(|| format!("Couldn't make {} for {}", data.display(), server.name))?;
        mounts.push(Mount {
            host: data,
            guest: "/data".into(),
            writable: true,
        });
        let worktrees = cache::worktree_data(kept, &plugin.key());
        mounts.push(Mount {
            host: record(&worktrees, worktree)?,
            guest: protocol::WORKTREE_DATA.into(),
            writable: true,
        });
        prune_later(vec![worktrees]);
    }
    let jdks = lent.jdks();
    mounts.extend(lent.mounts);
    let has_paths = (server.options.iter()).any(|option| option.kind == OptionKind::Paths);
    let copies = match kept.as_ref().filter(|_| has_paths) {
        Some(kept) => {
            let worktrees = cache::lent(kept, &plugin.key());
            let copies = record(&worktrees, worktree)?;
            prune_later(vec![worktrees]);
            Some(copies)
        }
        None => None,
    };
    let places = chosen::Places {
        worktree,
        home: home.as_deref(),
        copies: copies.as_deref(),
    };
    let mut options = chosen::Options::new(&server.options, &options, &places);
    if let Some(copies) = &copies {
        // Those of files that changed, or were chosen before.
        install::prune(copies, &[]);
    }
    mounts.append(&mut options.mounts);
    let builds = match (builds, &kept, &sandbox_state) {
        (Some((files, places, reads_repository)), Some(kept), Some(sandbox_state)) => {
            let tools = Tools {
                plugin: plugin.key(),
                host: host.clone(),
                places,
                sandboxed,
                sandbox_state: sandbox_state.clone(),
                files,
                reads_repository,
                fetch: downloads.fetch.clone(),
            };
            let builds = cache::builds(kept, &plugin.key());
            Some(WorktreeBuilds::new(worktree, &builds, tools)?)
        }
        _ => None,
    };
    mounts.extend(builds.iter().flat_map(WorktreeBuilds::mounts));
    let (stopped, stopped_receiver) = oneshot::channel();
    let (show_items, items) = model::items_channel();
    let shared = Arc::new(Shared {
        running: AtomicBool::new(true),
        progress,
        state: Mutex::new(SharedState {
            files: HashMap::new(),
            revisions: HashMap::new(),
            items: Vec::new(),
            show_items,
            clicked: Vec::new(),
            stopped: Some(stopped),
        }),
    });
    let (sender, receiver) = std_mpsc::channel();
    let failed = sender.clone();
    let process::Started {
        mut instance,
        stop,
        left_out,
    } = process::start(process::Start {
        host,
        id: &plugin.key(),
        name: &plugin.manifest.name,
        module: &plugin.module(server),
        sandbox: Sandbox { mounts },
        compiled: kept.map(|kept| cache::modules(&kept, &plugin.key())),
        sandboxed,
        sandbox_state,
        language: Some(shared.clone()),
        failed: Box::new(move |reason| {
            failed.send(Message::Failed(reason)).ok();
        }),
        abandoned,
        downloads,
        builds: Builds(builds.map(|builds| Arc::new(builds) as _)),
    })
    .with_context(|| format!("Couldn't start {}", server.name))?;
    if let Some(needed) =
        (left_out.iter()).find(|guest| ["/workspace", "/plugin"].contains(&guest.as_str()))
    {
        stop.stop();
        bail!("{} couldn't read what it sees at {needed}", server.name);
    }
    lent.folders
        .retain(|folder| !left_out.contains(&folder.guest));
    let jdks: Vec<_> = (jdks.into_iter())
        .filter(|(guest, ..)| !left_out.contains(guest))
        .map(|(_, name, path)| (name, path))
        .collect();
    options.started(&jdks, &left_out);
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let started = instance.call(calls::Start {
        id: server.id.clone(),
        options: options.values,
        threads: u32::try_from(threads).unwrap_or(u32::MAX),
        folders: lent.folders,
        folders_off: lent.off,
        permissions: (permissions.into_iter())
            .map(|(kind, withheld)| protocol::AskedPermission {
                kind: kind.key().to_owned(),
                withheld,
            })
            .collect(),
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
    // Without it, the server hears only that anything may have changed, each time Tarkka's window
    // comes back to the front.
    let watching = watch::watch(worktree, {
        let sender = sender.clone();
        move |paths| {
            let call: Call = Box::new(move |server: &mut Server| {
                server.instance.call(calls::FilesChanged {
                    server: server.id,
                    paths,
                })
            });
            sender.send(Message::Call(call)).ok();
        }
    })
    .ok();
    let session = Arc::new(PluginSession {
        sender,
        stop: stop.clone(),
        shared: shared.clone(),
        watching,
    });
    let started = Started {
        session,
        stopped: stopped_receiver,
        items,
    };
    let server = Server {
        instance,
        stop,
        id,
        documents: HashMap::new(),
        _lent: options.held,
    };
    Ok((server, started, receiver, shared))
}

/// The folders lent to a server for its plugin's `[[folder]]`s, and how it's told of them.
struct Lent {
    mounts: Vec<Mount>,
    folders: Vec<protocol::LentFolder>,
    /// The kinds turned off.
    off: Vec<String>,
}

impl Lent {
    /// Each JDK, with where the server sees it, the name it's lent under, and its path.
    fn jdks(&self) -> Vec<(String, String, PathBuf)> {
        (self.folders.iter().zip(&self.mounts))
            .filter(|(folder, _)| folder.kind == FolderKind::Jdks.key())
            .map(|(folder, mount)| {
                let name = folder.guest.rsplit('/').next().unwrap_or_default();
                (folder.guest.clone(), name.to_owned(), mount.host.clone())
            })
            .collect()
    }
}

/// Each folder in `places` of a kind `on` asks for, read-only, where the request says, and none
/// of the kinds `off` asks for.
fn lend(places: &Places, on: &[FolderRequest], off: &[FolderRequest]) -> Lent {
    let mut lent = Lent {
        mounts: Vec::new(),
        folders: Vec::new(),
        off: off
            .iter()
            .map(|folder| folder.kind.key().to_owned())
            .collect(),
    };
    for request in on {
        for found in places.find(request.kind) {
            let guest = match found.name {
                Some(name) => format!("{}/{name}", request.guest),
                None => request.guest.clone(),
            };
            lent.folders.push(protocol::LentFolder {
                kind: request.kind.key().to_owned(),
                guest: guest.clone(),
            });
            lent.mounts.push(Mount {
                guest,
                host: found.path,
                writable: false,
            });
        }
    }
    lent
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
    documents: HashMap<FileRef, DocumentId>,
    /// The copies of files lent to it.
    _lent: Vec<Held>,
}

impl Server {
    /// Opens a file, which a server may refuse without failing.
    fn open(&mut self, call: calls::Open) -> Result<()> {
        let file = call.file.clone();
        match self.instance.call(call)? {
            Ok(document) => {
                self.documents.insert(file, document);
            }
            Err(error) => {
                let name = name(&file);
                eprintln!("Couldn't open {name} in a plugin's server: {error}");
            }
        }
        Ok(())
    }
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
    /// Where the server's work goes.
    progress: ProgressSender,
}

struct SharedState {
    files: HashMap<FileRef, OpenFile>,
    /// The last revision given to each file that was opened, so one opened again starts after
    /// it, and diagnostics for its text before can't be taken for its text now.
    revisions: HashMap<FileRef, u64>,
    /// The server's items in the title bar, in the order they were first set.
    items: Vec<ServerItem>,
    /// Where they go, all of them each time one changes.
    show_items: ItemsSender,
    /// The IDs of each item and action that was clicked and that the server hasn't heard of yet.
    clicked: Vec<(String, String)>,
    /// Taken when the server stops, or when its session's dropped so nothing reports it.
    stopped: Option<oneshot::Sender<String>>,
}

impl SharedState {
    fn has_action(&self, item: &str, action: &str) -> bool {
        (self.items.iter())
            .filter(|shown| shown.id == item)
            .any(|shown| shown.actions.iter().any(|known| known.id == action))
    }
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

    /// The server's diagnostics for an open file, from any of its threads. A file it supplies has
    /// none, so its ID here would be a path that isn't open.
    pub(crate) fn publish_diagnostics(&self, call: host::PublishDiagnostics) {
        let state = self.state();
        let Some(file) = state.files.get(&FileRef::Worktree(call.path)) else {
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

    /// Reports setting up the server's sandbox as its work.
    pub(crate) fn setup(&self) -> SetupProgress {
        SetupProgress::new(&self.progress)
    }

    /// The work the plugin calls `id`, as it is now, or `None` when it's done. Its IDs are kept
    /// apart from Tarkka's own, such as [`SetupProgress::ID`], so it can't end Tarkka's work.
    pub(crate) fn progress(&self, id: String, progress: Option<ServerProgress>) {
        self.progress
            .unbounded_send(ProgressUpdate {
                id: format!("{PLUGIN_PROGRESS}{id}"),
                progress,
            })
            .ok();
    }

    /// Shows `item` in the title bar as the one the plugin calls `id`, or takes that one off for
    /// `None`.
    pub(crate) fn set_item(&self, id: String, item: Option<protocol::TitleBarItem>) {
        if id.len() > protocol::TitleBarItem::LONGEST_ID {
            return;
        }
        let known = |item: &ServerItem| item.id == id;
        let mut state = self.state();
        let items = &mut state.items;
        let known = items.iter().position(known);
        let item = item.and_then(|item| shown_item(id, item));
        match (known, item) {
            (Some(at), Some(item)) if items[at] == item => return,
            (Some(at), Some(item)) => items[at] = item,
            (Some(at), None) => {
                items.remove(at);
            }
            (None, Some(item)) if items.len() < protocol::TitleBarItem::MOST => items.push(item),
            (None, _) => return,
        }
        let items = items.clone();
        state.show_items.send(items);
    }

    /// Notes a click on an item's action for the server to hear of. False when the item or its
    /// action is gone, or when it already has that click to hear of.
    fn click(&self, item: &str, action: &str) -> bool {
        let mut state = self.state();
        let click = (item.to_owned(), action.to_owned());
        let is_new = state.has_action(item, action) && !state.clicked.contains(&click);
        if is_new {
            state.clicked.push(click);
        }
        is_new
    }

    /// Takes the click [`Self::click`] noted as the server gets to it. False when the item or its
    /// action went meanwhile.
    fn take_click(&self, item: &str, action: &str) -> bool {
        let mut state = self.state();
        (state.clicked).retain(|(on, clicked)| (on.as_str(), clicked.as_str()) != (item, action));
        state.has_action(item, action)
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
    /// The server's worktree, watched so it hears which files changed, unless it couldn't be.
    watching: Option<Watch>,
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

impl PluginSession {
    fn open_file(
        &self,
        key: FileRef,
        language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        if !self.is_running() {
            bail!("the server stopped");
        }
        if text.rope().len_bytes() > process::MAX_TEXT {
            bail!("{} is too large for a plugin's server", name(&key));
        }
        let (events, receiver) = mpsc::unbounded();
        let revision = {
            let mut state = self.shared.state();
            if state.files.contains_key(&key) {
                bail!("{} is open already", name(&key));
            }
            let revision = state.revisions.get(&key).map_or(0, |last| last + 1);
            state.revisions.insert(key.clone(), revision);
            state.files.insert(
                key.clone(),
                OpenFile {
                    events,
                    versions: VecDeque::from([(revision, text.clone())]),
                },
            );
            revision
        };
        let (file, contents) = (key.clone(), text.rope().to_string());
        let language = language.to_owned();
        let file_language = language.clone();
        let call: Call = Box::new(move |server: &mut Server| {
            server.open(calls::Open {
                server: server.id,
                file,
                language,
                text: contents,
                revision,
            })
        });
        self.sender
            .send(Message::Call(call))
            .map_err(|_| anyhow!("the server stopped"))?;
        let file = PluginFile {
            file: key,
            language: file_language,
            revision,
            latest: text,
            sender: self.sender.clone(),
            shared: self.shared.clone(),
        };
        Ok((Box::new(file), receiver))
    }
}

impl LanguageSession for PluginSession {
    fn open(
        &self,
        path: &Path,
        language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        let Some(path) = path.to_str().map(|path| path.replace('\\', "/")) else {
            bail!("{} isn't valid UTF-8", path.display());
        };
        self.open_file(FileRef::Worktree(path), language, text)
    }

    fn open_supplied(
        &self,
        file: &SuppliedFile,
        language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        let file = protocol::Supplied {
            id: file.id.to_string(),
            name: file.name.to_string(),
            from: file.from.to_string(),
        };
        self.open_file(FileRef::Supplied(file), language, text)
    }

    fn supplied_text(&self, file: &SuppliedFile) -> BoxFuture<'static, Result<String>> {
        let (answer, answered) = oneshot::channel();
        let (id, name) = (file.id.to_string(), file.name.clone());
        let call: Call = Box::new(move |server: &mut Server| {
            // Closed again before the server got to it.
            if answer.is_canceled() {
                return Ok(());
            }
            let server_id = server.id;
            let text = server.instance.call(calls::SuppliedText {
                server: server_id,
                id,
            })?;
            let text = match text {
                Ok(text) if text.len() > process::MAX_TEXT => {
                    Err(anyhow!("{name} is too large to show"))
                }
                text => text.map_err(|why| anyhow!(why)),
            };
            answer.send(text).ok();
            Ok(())
        });
        // When the server stopped, the answer goes with the call.
        self.sender.send(Message::Call(call)).ok();
        async move {
            let stopped = |_| Err(anyhow!("the language server stopped"));
            answered.await.unwrap_or_else(stopped)
        }
        .boxed()
    }

    fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    fn files_changed(&self, paths: Option<&[PathBuf]>) {
        // The watcher already said what changed, so the server needn't check everything.
        if paths.is_none() && self.watching.is_some() {
            return;
        }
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

    fn act_on_item(&self, item: &str, action: &str) {
        if !self.shared.click(item, action) {
            return;
        }
        let (item, action) = (item.to_owned(), action.to_owned());
        let shared = self.shared.clone();
        let call: Call = Box::new(move |server: &mut Server| {
            if !shared.take_click(&item, &action) {
                return Ok(());
            }
            server.instance.call(calls::ActOnTitleBarItem {
                server: server.id,
                item,
                action,
            })
        });
        // The items of a server that stopped go with it.
        self.sender.send(Message::Call(call)).ok();
    }
}

/// The one edit that turns `old` into `new`: what's between the start and end they share, so a
/// keystroke sends a character rather than the file.
pub(crate) fn edit(old: &Rope, new: &Rope) -> protocol::Edit {
    let mut start = (old.bytes())
        .zip(new.bytes())
        .take_while(|(old, new)| old == new)
        .count();
    // Both share the bytes before it, so a character boundary in one is one in the other.
    let continues = |rope: &Rope, at: usize| at < rope.len_bytes() && rope.byte(at) & 0xc0 == 0x80;
    while continues(old, start) {
        start -= 1;
    }
    let most = old.len_bytes().min(new.len_bytes()) - start;
    let (mut olds, mut news) = (old.bytes_at(old.len_bytes()), new.bytes_at(new.len_bytes()));
    let mut shared = 0;
    while shared < most && olds.prev().is_some_and(|byte| Some(byte) == news.prev()) {
        shared += 1;
    }
    while shared > 0 && continues(old, old.len_bytes() - shared) {
        shared -= 1;
    }
    let (old_end, new_end) = (old.len_bytes() - shared, new.len_bytes() - shared);
    protocol::Edit {
        span: protocol::Span::new(start, old_end),
        text: new.byte_slice(start..new_end).to_string(),
    }
}

/// What `file` is called in a message.
fn name(file: &FileRef) -> &str {
    match file {
        FileRef::Worktree(path) => path,
        FileRef::Supplied(file) => &file.name,
    }
}

/// A file open in a plugin's server.
struct PluginFile {
    file: FileRef,
    language: String,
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
        let file = self.file.clone();
        let boxed: Call = Box::new(move |server: &mut Server| {
            let document = server.documents.get(&file).copied();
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
        let file = self.file.clone();
        let sent = self.call(move |instance, document| {
            if cancelled_call.load(Ordering::Acquire) {
                return Ok(());
            }
            let Some(document) = document else {
                answer
                    .send(Err(anyhow!("the server wouldn't open {}", name(&file))))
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
        self.shared.state().files.remove(&self.file);
        let file = self.file.clone();
        let close: Call =
            Box::new(
                move |server: &mut Server| match server.documents.remove(&file) {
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
        let edit = edit(self.latest.rope(), text.rope());
        self.latest = text.clone();
        {
            let mut state = self.shared.state();
            state.revisions.insert(self.file.clone(), revision);
            if let Some(file) = state.files.get_mut(&self.file) {
                file.versions.push_back((revision, text.clone()));
                while file.versions.len() > VERSIONS_KEPT {
                    file.versions.pop_front();
                }
            }
        }
        let (file, language) = (self.file.clone(), self.language.clone());
        let change: Call = Box::new(move |server: &mut Server| {
            let Some(&document) = server.documents.get(&file) else {
                return Ok(());
            };
            let changed = server.instance.call(calls::Change {
                document,
                revision,
                edits: vec![edit],
            })?;
            let Err(reason) = changed else {
                return Ok(());
            };
            // Its copy isn't Tarkka's, so it gets Tarkka's whole.
            eprintln!(
                "A plugin's server lost track of {}, so it's opened again: {reason}",
                name(&file)
            );
            server.documents.remove(&file);
            server.instance.call(calls::Close { document })?;
            server.open(calls::Open {
                server: server.id,
                file,
                language,
                text: text.rope().to_string(),
                revision,
            })
        });
        self.sender
            .send(Message::Call(change))
            .map_err(|_| anyhow!("the server stopped"))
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
                let file = match location.file {
                    FileRef::Worktree(path) => DefinedIn::Worktree(inside_worktree(&path)?),
                    FileRef::Supplied(file) => DefinedIn::Supplied(supplied(file)?),
                };
                Some(Definition {
                    file,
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

/// `path`, unless it leads out of the worktree, where a plugin can't send Tarkka.
fn inside_worktree(path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    let mut parts = path.components();
    let is_plain = parts.all(|part| matches!(part, PathComponent::Normal(_)));
    (is_plain && path.file_name().is_some()).then_some(path)
}

/// Whether `c` shows nothing, or turns the text around it, as in `gnp.java` for `avaj.png`.
fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}')
        || matches!(c, '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// `item`, which the plugin calls `id`, as Tarkka shows it, cut to the most of it that it shows. It
/// can quote a project's build, so it could be anyone's text. `None` when it has no label to show.
fn shown_item(id: String, item: protocol::TitleBarItem) -> Option<ServerItem> {
    use protocol::{ItemIcon as Icon, ItemTone as Tone, TitleBarItem};
    // Something stands in for each character that shows nothing. Without it, the backticks around
    // one would join, and could end the block of code the plugin put them in.
    let description = item.description.map(|description| {
        let lines = description.replace("\r\n", "\n").replace('\r', "\n");
        (lines.replace('\t', "    ").chars())
            .map(|c| match c {
                '\n' => c,
                c if unseen(c) => char::REPLACEMENT_CHARACTER,
                c => c,
            })
            .collect::<String>()
    });
    let description = description.as_deref().map(str::trim_end);
    let actions = item.actions.into_iter();
    // One cut short could be another's.
    let actions = actions.filter(|action| action.id.len() <= TitleBarItem::LONGEST_ID);
    let actions = actions.filter_map(|action| {
        Some(ItemAction {
            id: action.id,
            label: shown_label(&action.label)?,
        })
    });
    Some(ServerItem {
        id,
        label: shown_label(&item.label)?,
        icon: item.icon.map(|icon| match icon {
            Icon::Build => ItemIcon::Build,
            Icon::Library => ItemIcon::Library,
            Icon::Index => ItemIcon::Index,
            Icon::File => ItemIcon::File,
            Icon::Folder => ItemIcon::Folder,
            Icon::Network => ItemIcon::Network,
            Icon::Tests => ItemIcon::Tests,
            Icon::Version => ItemIcon::Version,
            Icon::Time => ItemIcon::Time,
        }),
        tone: match item.tone {
            Tone::Neutral => ItemTone::Neutral,
            Tone::Warning => ItemTone::Warning,
            Tone::Error => ItemTone::Error,
        },
        description: (description.filter(|description| !description.trim().is_empty()))
            .map(|description| cut(description, TitleBarItem::LONGEST_DESCRIPTION)),
        actions: actions.take(TitleBarItem::MOST_ACTIONS).collect(),
    })
}

/// An item's or an action's `label` on one line, or `None` when it's blank.
fn shown_label(label: &str) -> Option<String> {
    let label: String = (label.chars())
        .filter(|c| c.is_whitespace() || !unseen(*c))
        .collect();
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    (!label.is_empty()).then(|| cut(&label, protocol::TitleBarItem::LONGEST_LABEL))
}

/// `text`, ending in an ellipsis when it has more than `most` characters.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// `file` as Tarkka shows it: its name alone, in no folder, and one line of where it's from. `None`
/// when it has no name to show.
fn supplied(file: protocol::Supplied) -> Option<SuppliedFile> {
    let name = file.name.rsplit(['/', '\\']).next()?.trim();
    if matches!(name, "" | "." | "..") || name.len() > MAX_NAME || name.contains(unseen) {
        return None;
    }
    let from: String = (file.from.lines().next().unwrap_or_default().trim().chars())
        .filter(|c| !unseen(*c))
        .take(MAX_FROM)
        .collect();
    Some(SuppliedFile {
        name: name.to_owned().into(),
        from: from.into(),
        id: file.id.into(),
    })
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
mod tests;
