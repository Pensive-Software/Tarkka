//! The trait that language server backends implement, and what a server reports about a file.
//!
//! A server analyzes the files in one folder: a worktree, or a checkout of a pull request's newest
//! commit. Tarkka opens its copy of each file there, so the server reads unsaved edits, and asks it
//! about that text. Offsets are UTF-8 bytes in the snapshot a result is stamped with, never the
//! server's own coordinates.
//!
//! A server can also supply files that are in no worktree, such as the source of a library's class.
//! Tarkka opens one to show a definition in it, only to read, and asks the server about it too.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Debug,
    future::Future,
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

use anyhow::{Result, anyhow, bail};
use futures::{
    FutureExt,
    channel::{mpsc, oneshot},
    future::{self, BoxFuture},
    stream::StreamExt as _,
};
use gpui::SharedString;
use language::TokenSpan;
use text::{SourceStamp, TextSnapshot};

use crate::{FileKey, Notice, Source};

/// The folder a server analyzes, and whether a sandbox keeps it from the rest of the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Workspace<'a> {
    pub folder: &'a Path,
    /// For a pull request's files, the user's worktree of the repository they're opened from, whose
    /// installed packages a server can use. `None` for a worktree itself.
    pub opened_from: Option<&'a Path>,
    /// Whether what the folder's code runs, such as Rust build scripts, is kept from the user's
    /// files and keys. It is for a pull request's files, which whoever opened it wrote, and not
    /// for a worktree of a repository the user trusts, where they'd run the same code themselves.
    pub sandboxed: bool,
}

/// A server a backend can start, and the languages it analyzes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProvider {
    /// Its provider ID in the language registry, such as `rust-analyzer`.
    pub id: String,
    /// What it's called in messages, such as "rust-analyzer".
    pub label: String,
    /// The canonical IDs or aliases of the languages it analyzes.
    pub languages: Vec<String>,
    /// The languages it analyzes as the user knows them. Servers for the same group are
    /// alternatives, and one at a time analyzes it.
    pub group: LanguageGroup,
    /// What the user can choose about how it runs, such as how much it indexes.
    pub options: Vec<ServerOption>,
    /// Changes when the server does, as when its plugin is replaced, so one running the old
    /// version is started again.
    pub revision: String,
}

/// Languages that share their servers, such as JavaScript and TypeScript.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LanguageGroup {
    /// Its key in settings, such as `typescript`.
    pub id: String,
    /// Its name, such as "JavaScript and TypeScript".
    pub name: String,
}

/// One choice about how a server runs, given to it as it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerOption {
    /// Its key, such as `indexing`.
    pub key: String,
    pub name: String,
    pub description: String,
    pub kind: OptionKind,
}

/// What the user can give for an option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    /// One of these values, each with its label, the default first.
    Choice(Vec<(String, String)>),
    /// The path of one of the JDKs its plugin is lent, or nothing, for the server to choose.
    Jdk,
    /// Any number of strings.
    Strings,
    /// Any number of files and folders, each relative to the worktree or anywhere on this machine.
    /// The server can read them all.
    Paths,
}

impl ServerOption {
    pub fn default_value(&self) -> OptionValue {
        match &self.kind {
            OptionKind::Choice(choices) => {
                let first = choices.first().map(|(value, _)| value.clone());
                OptionValue::Text(first.unwrap_or_default())
            }
            OptionKind::Jdk => OptionValue::Text(String::new()),
            OptionKind::Strings | OptionKind::Paths => OptionValue::List(Vec::new()),
        }
    }

    /// Whether `value` is one it can have.
    pub fn accepts(&self, value: &OptionValue) -> bool {
        match (&self.kind, value) {
            (OptionKind::Choice(choices), OptionValue::Text(value)) => {
                choices.iter().any(|(offered, _)| offered == value)
            }
            (OptionKind::Jdk, OptionValue::Text(_))
            | (OptionKind::Strings | OptionKind::Paths, OptionValue::List(_)) => true,
            _ => false,
        }
    }
}

/// What the user gave for an option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionValue {
    /// For a choice or a JDK, which is empty when the server chooses.
    Text(String),
    /// For strings and paths.
    List(Vec<String>),
}

/// The value of each of a server's options, by key.
pub type ServerOptions = BTreeMap<String, OptionValue>;

/// Where a plugin comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginSource {
    /// Part of Tarkka, though Settings lists it as a plugin, as it does rust-analyzer.
    Tarkka,
    /// It comes with Tarkka, which downloads the version it was built for.
    Bundled,
    /// The user installed it.
    Installed,
}

/// Which plugins the user wants, by ID, wherever they're asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginChoices {
    /// Turned off everywhere, in each project too, so there's no need to download them.
    pub off: BTreeSet<String>,
    /// Those that come with Tarkka whose copy in the plugins folder is used instead.
    pub local: BTreeSet<String>,
}

/// A plugin, which Settings lists with its servers, the folders it reads and the
/// permissions it asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSummary {
    /// Its ID, such as `java`, which its settings are keyed by.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub source: PluginSource,
    /// Whether it comes with Tarkka and there's a copy of it in the plugins folder, which can be
    /// used instead.
    pub has_local_copy: bool,
    /// The provider IDs of its servers. It has none until it's downloaded.
    pub servers: Vec<String>,
    /// The folders outside the worktree its servers read.
    pub folders: Vec<PluginFolder>,
    /// What it asks to do beyond reading, which only a plugin trusted may.
    pub permissions: Vec<PluginPermission>,
    /// Names this build of it, its manifest and modules, so trusting it trusts only them, and an
    /// update must be trusted again.
    pub fingerprint: String,
}

/// A permission a plugin asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginPermission {
    /// The kind's key, such as `network`.
    pub kind: String,
    /// What the kind lets it do, such as "Download files".
    pub label: String,
    /// What the plugin says it needs it for.
    pub why: String,
}

/// A kind of folder a plugin's servers read, such as the JDKs installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginFolder {
    /// The kind's key, such as `jdks`.
    pub kind: String,
    /// What the kind is called, such as "Installed JDKs".
    pub label: String,
    /// What the plugin says it reads in them.
    pub why: String,
    /// The folders of the kind on this machine, which its servers read unless it's turned off.
    pub found: Vec<FoundFolder>,
}

/// A folder on this machine of a kind plugins read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundFolder {
    /// What tells it from the others of its kind, such as `jdk-21.0.2`, for a kind with many.
    pub name: Option<String>,
    pub path: PathBuf,
}

/// Kinds of folder turned off, each as a plugin's ID and the kind's key.
pub type FoldersOff = BTreeSet<(String, String)>;

/// The plugins the user trusts, each as its ID and the fingerprint of the build trusted.
pub type Trusted = BTreeSet<(String, String)>;

/// Nothing it does blocks: starting a server answers once it's running, and a running session's
/// replies and events arrive on channels.
pub trait LanguageServerBackend: Send + Sync + Debug {
    /// Every server it can start, which changes only when [`Self::refresh_plugins`] is called.
    fn providers(&self) -> Vec<ServerProvider>;

    /// Starts the server `provider` names for `workspace`, with `options` holding
    /// a value for each of its options, answering once it's installed, which can take minutes
    /// the first time, and its process runs. It then initializes in the background, and files
    /// opened meanwhile wait for it. `progress` hears about the work it does, such as setting up
    /// as it starts and indexing once it runs, until the server stops.
    fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting;

    /// The folder that the files of pull requests go in, for servers to analyze, for the repository
    /// that the worktree at `worktree` is of. It can make the folder, so call it off the main
    /// thread. Fails when there's nowhere to keep one, as in a backend that never needs one.
    fn checkouts(&self, _worktree: &Path) -> Result<PathBuf> {
        bail!("there's nowhere to keep a pull request's files")
    }

    /// The plugins its servers are from. A backend without plugins has one for each server.
    fn plugins(&self) -> Vec<PluginSummary> {
        let providers = self.providers().into_iter();
        providers.map(PluginSummary::of_server).collect()
    }

    /// Finds the plugins installed again, as when one was added, replaced or removed, returning
    /// what to tell the user. It reads the disk, so call it off the main thread.
    fn refresh_plugins(&self, _choices: &PluginChoices) -> Vec<Notice> {
        Vec::new()
    }

    /// Downloads the plugins that come with Tarkka and aren't here yet, returning whether there
    /// are any to refresh for, and what to tell the user. It can take minutes, so call it off the
    /// main thread.
    fn fetch_plugins(&self, _choices: &PluginChoices) -> (bool, Vec<Notice>) {
        (false, Vec::new())
    }

    /// Calls `changed` when a plugin may have been installed, replaced or removed, until what it
    /// returns is dropped.
    fn watch_plugins(&self, _changed: Box<dyn Fn() + Send>) -> Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }

    /// Lends no folder of the kinds `off` names to servers that start from now on.
    fn set_plugin_folders_off(&self, _off: FoldersOff) {}

    /// Grants the permissions they ask for to the plugins in `trusted`, for servers that start
    /// from now on. Until it's first called, only plugins bundled with Tarkka have them.
    fn set_plugin_trusted(&self, _trusted: Trusted) {}
}

impl PluginSummary {
    /// The plugin that `server`, which is part of Tarkka, is listed as.
    pub fn of_server(server: ServerProvider) -> Self {
        Self {
            name: server.label,
            version: String::new(),
            description: format!("Analyzes {} files", server.group.name),
            source: PluginSource::Tarkka,
            has_local_copy: false,
            servers: vec![server.id.clone()],
            folders: Vec::new(),
            permissions: Vec::new(),
            fingerprint: String::new(),
            id: server.id,
        }
    }
}

pub type Starting = BoxFuture<'static, Result<Started>>;

pub struct Started {
    pub session: Arc<dyn LanguageSession>,
    /// Answers once, with why, when the server stops.
    pub stopped: oneshot::Receiver<String>,
    /// Everything the server shows in the title bar, as it changes.
    pub items: ItemsReceiver,
}

/// Where a server says what it shows in the title bar, and where that's read. Only the latest is
/// kept, so a server that changes it faster than Tarkka reads it holds no more memory.
pub fn items_channel() -> (ItemsSender, ItemsReceiver) {
    let latest = Arc::new(Mutex::new(None));
    // A sender has room for one wake-up, and the one waiting brings the latest.
    let (wake, woken) = mpsc::channel(0);
    let sender = ItemsSender {
        latest: latest.clone(),
        wake,
    };
    (sender, ItemsReceiver { latest, woken })
}

type LatestItems = Arc<Mutex<Option<Vec<ServerItem>>>>;

#[derive(Debug)]
pub struct ItemsSender {
    latest: LatestItems,
    wake: mpsc::Sender<()>,
}

impl ItemsSender {
    /// Shows `items`, which are all of the server's, in place of any not read yet.
    pub fn send(&mut self, items: Vec<ServerItem>) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(items);
        // Full when a wake-up is waiting already.
        self.wake.try_send(()).ok();
    }
}

#[derive(Debug)]
pub struct ItemsReceiver {
    latest: LatestItems,
    woken: mpsc::Receiver<()>,
}

impl ItemsReceiver {
    /// The server's items once they've changed, or `None` once its sender's gone.
    pub async fn next(&mut self) -> Option<Vec<ServerItem>> {
        loop {
            self.woken.next().await?;
            let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
            // The wake-up before may have brought what this one's for.
            if let Some(items) = latest.take() {
                return Some(items);
            }
        }
    }
}

/// Something a server says about its worktree in the title bar, such as that the project's build
/// failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerItem {
    /// The server's name for it, which tells it from its others.
    pub id: String,
    /// A few words, on one line.
    pub label: String,
    /// What it leads with, or `None` for its tone's own.
    pub icon: Option<ItemIcon>,
    pub tone: ItemTone,
    /// Markdown to read about it, which can quote anything.
    pub description: Option<String>,
    pub actions: Vec<ItemAction>,
}

/// Something to click on a server's item, such as "Retry build".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemAction {
    /// The server's name for it, which tells it from the item's others.
    pub id: String,
    /// A few words, on one line.
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemTone {
    Neutral,
    Warning,
    Error,
}

/// What an item is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemIcon {
    Build,
    Library,
    Index,
    File,
    Folder,
    Network,
    Tests,
    Version,
    Time,
}

/// Work a server says it's doing, which can take a while, such as indexing.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerProgress {
    /// What it's doing, such as "Indexing".
    pub title: String,
    /// More about it, such as the crate it's on.
    pub message: Option<String>,
    /// How far along it is, from 0 to 1, when it knows.
    pub fraction: Option<f32>,
}

/// A change to the work a server is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressUpdate {
    /// Which of its work this is, as it can do more than one at once.
    pub id: String,
    /// The work as it is now, or `None` when it's done.
    pub progress: Option<ServerProgress>,
}

/// Where a server's work goes, as it begins, goes on and ends.
pub type ProgressSender = mpsc::UnboundedSender<ProgressUpdate>;

/// Reports setting up a server's sandbox as its work, which on Windows can take minutes the first
/// time it's given a large folder. The work ends when this is dropped, if it began.
pub struct SetupProgress {
    progress: ProgressSender,
    begun: AtomicBool,
}

impl SetupProgress {
    /// Its ID among the server's work.
    pub const ID: &str = "sandbox";
    pub const TITLE: &str = "Setting up its sandbox";

    pub fn new(progress: &ProgressSender) -> Self {
        Self {
            progress: progress.clone(),
            begun: AtomicBool::new(false),
        }
    }

    /// How far it's got, if it knows.
    pub fn report(&self, fraction: Option<f32>) {
        self.begun.store(true, Ordering::Relaxed);
        self.send(Some(ServerProgress {
            title: Self::TITLE.into(),
            message: None,
            fraction,
        }));
    }

    fn send(&self, progress: Option<ServerProgress>) {
        let update = ProgressUpdate {
            id: Self::ID.into(),
            progress,
        };
        self.progress.unbounded_send(update).ok();
    }
}

impl Drop for SetupProgress {
    fn drop(&mut self) {
        if *self.begun.get_mut() {
            self.send(None);
        }
    }
}

/// One running server for one worktree.
pub trait LanguageSession: Send + Sync {
    /// Opens the file at `path`, relative to the worktree, with `text` as the server's copy until
    /// the returned file is dropped. What the server reports about it arrives on the receiver.
    fn open(
        &self,
        path: &Path,
        language: &str,
        text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)>;

    /// Opens `file`, which this server or one it took the place of supplies, as [`Self::open`]
    /// opens the worktree's, but with no diagnostics. `text` is what [`Self::supplied_text`] gave.
    fn open_supplied(
        &self,
        file: &SuppliedFile,
        _language: &str,
        _text: TextSnapshot,
    ) -> Result<(Box<dyn SessionFile>, mpsc::UnboundedReceiver<FileEvent>)> {
        Err(supplies_none(file))
    }

    /// The whole text of a file the server said it supplies.
    fn supplied_text(&self, file: &SuppliedFile) -> BoxFuture<'static, Result<String>> {
        future::ready(Err(supplies_none(file))).boxed()
    }

    /// Whether its process is still running. A stopped session never starts again.
    fn is_running(&self) -> bool;

    /// Tells the server files in the worktree may have changed on disk: the ones in `paths`,
    /// relative to the worktree, or any file when it's `None`. Servers that watch the worktree
    /// themselves, as language server processes do, ignore it.
    fn files_changed(&self, paths: Option<&[PathBuf]>) {
        let _ = paths;
    }

    /// Tells the server that the action `action` of its item `item` was clicked, without waiting
    /// for it. One that has neither by then ignores it.
    fn act_on_item(&self, item: &str, action: &str) {
        let _ = (item, action);
    }
}

fn supplies_none(file: &SuppliedFile) -> anyhow::Error {
    anyhow!("the language server has no {} to show", file.name)
}

/// A file open in a session. Requests ask about the text of the last [`Self::change`].
pub trait SessionFile: Send {
    /// Replaces the server's copy with `text`, a later snapshot of the same source.
    fn change(&mut self, text: TextSnapshot) -> Result<()>;

    /// Tells the server the file on disk now matches its copy.
    fn saved(&mut self) -> Result<()>;

    /// What the server says about the symbol at `offset`, if anything.
    fn hover(&self, offset: usize) -> Reply<Option<Hover>>;

    /// Where the symbol at `offset` is defined, when that's in the worktree or a file the server
    /// supplies.
    fn definition(&self, offset: usize) -> Reply<Option<Definition>>;

    /// The hints the server shows in the bytes in `range`, in order.
    fn inlay_hints(&self, range: Range<usize>) -> Reply<Vec<InlayHint>>;

    /// The server's colors for the names and words in the lines `range` touches, in order and
    /// without overlaps. Tokens it can't give a role leave nothing, so the syntax colors stay.
    fn semantic_tokens(&self, range: Range<usize>) -> Reply<Vec<TokenSpan>>;
}

/// What a session reports about one open file.
#[derive(Clone, Debug)]
pub enum FileEvent {
    /// Every problem the server knows of in the file, replacing the ones before.
    Diagnostics(Stamped<Vec<Diagnostic>>),
    /// The server's analysis changed without an edit, such as once a project finishes loading,
    /// so hints and tokens asked for before are out of date.
    Refresh,
    /// The server stopped, with why.
    Stopped(String),
}

/// A result, with the snapshot its offsets are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamped<T> {
    pub stamp: SourceStamp,
    pub value: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Range<usize>,
    pub severity: DiagnosticSeverity,
    pub message: String,
    /// What reported it, such as `rustc` or `clippy`.
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlayHintKind {
    /// An inferred type, such as `: Vec<u8>` after a binding.
    Type,
    /// A parameter's name, before the argument it names.
    Parameter,
    Other,
}

/// Text the editor shows at one offset without it being in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    pub offset: usize,
    /// What shows, with any padding the server asked for included.
    pub label: String,
    pub kind: InlayHintKind,
    /// The whole label, when `label` shortens it.
    pub tooltip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    /// The symbol it's about, when the server says.
    pub range: Option<Range<usize>>,
    /// Markdown, with code in fenced blocks.
    pub markdown: String,
}

/// Where a symbol is defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub file: DefinedIn,
    /// The byte its name starts at, in the text the server has for that file.
    pub offset: usize,
}

/// The file a symbol is defined in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DefinedIn {
    /// A file in the worktree, by its path relative to it.
    Worktree(PathBuf),
    /// One the server supplies.
    Supplied(SuppliedFile),
}

/// A file that's in no worktree, such as the source of a library's class, whose text a language
/// server has.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SuppliedFile {
    /// What the server knows it by. It means nothing to Tarkka.
    pub id: SharedString,
    /// Its name alone, such as `String.java`, in no folder.
    pub name: SharedString,
    /// Where it's from, such as `java.base, JDK 21`.
    pub from: SharedString,
}

impl Definition {
    /// In the worktree's file at `path`.
    pub fn at(path: impl Into<PathBuf>, offset: usize) -> Self {
        Self {
            file: DefinedIn::Worktree(path.into()),
            offset,
        }
    }

    /// The file it's in, as `server`, by provider ID, told a file from `asked` of it. What a pull
    /// request's file uses is the pull request's too.
    pub(crate) fn key(self, server: SharedString, asked: &Source) -> FileKey {
        match self.file {
            DefinedIn::Worktree(path) => FileKey {
                source: match asked {
                    Source::Between { .. } => asked.clone(),
                    _ => Source::Uncommitted,
                },
                path,
            },
            DefinedIn::Supplied(file) => FileKey::supplied(server, file),
        }
    }
}

/// The answer to one request, which cancels the request when it's dropped unanswered.
pub struct Reply<T> {
    receiver: oneshot::Receiver<Result<Stamped<T>>>,
    cancel: Option<Box<dyn FnOnce() + Send>>,
}

impl<T> Reply<T> {
    /// Waits for `receiver`, and runs `cancel` if the reply is dropped before it answers.
    pub fn new(
        receiver: oneshot::Receiver<Result<Stamped<T>>>,
        cancel: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            receiver,
            cancel: Some(Box::new(cancel)),
        }
    }

    /// An answer that's already known.
    pub fn ready(result: Result<Stamped<T>>) -> Self {
        let (sender, receiver) = oneshot::channel();
        sender.send(result).ok();
        Self {
            receiver,
            cancel: None,
        }
    }
}

impl<T> Future for Reply<T> {
    type Output = Result<Stamped<T>>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let answer = futures::ready!(self.receiver.poll_unpin(cx));
        self.cancel = None;
        Poll::Ready(answer.unwrap_or_else(|_| Err(anyhow!("the language server stopped"))))
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}
