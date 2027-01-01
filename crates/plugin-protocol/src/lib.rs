//! The protocol between Tarkka and its plugins: the calls each side makes, and how they cross
//! into and out of a plugin's WebAssembly.
//!
//! [`calls`] are what Tarkka asks of a plugin, and [`host`] what a plugin asks of Tarkka. Each
//! call is a struct whose [`Call::Reply`] is what answers it. Calls and replies cross as
//! [postcard](https://docs.rs/postcard), through the calling convention below.
//!
//! Every offset and span is in UTF-8 bytes, in the text Tarkka last gave the plugin for that
//! file, so neither side converts positions. Paths are relative to the worktree and separated by
//! `/`.
//!
//! # The calling convention
//!
//! A plugin is a WebAssembly module built for `wasm32-wasip1-threads`, or for `wasm32-wasip1`
//! when it starts no threads. It gets WASI preview 1's files, clocks and random numbers, but sees
//! only the folders Tarkka lends it, and can't run programs or open sockets.
//!
//! It exports, besides its `memory`:
//! - `tarkka_protocol() -> u32`: the [`VERSION`] it was built with. Tarkka runs only a plugin
//!   built with its own.
//! - `tarkka_alloc(len: u32) -> u32`: `len` bytes for Tarkka to write a request into. The plugin
//!   owns them from then on.
//! - `tarkka_call(ptr: u32, len: u32) -> u64`: answers the [`calls::Request`] Tarkka wrote at
//!   `ptr`, returning where its reply is, as `ptr << 32 | len`. Tarkka reads the reply, then
//!   frees it.
//! - `tarkka_free(ptr: u32, len: u32)`: frees a reply.
//!
//! It imports `tarkka.call(ptr: u32, len: u32) -> u64`, which answers the [`host::Request`] at
//! `ptr`. The plugin still owns the request. Tarkka writes the reply into bytes it gets from
//! `tarkka_alloc` and returns where they are, as `tarkka_call` does, and the plugin owns those.
//! An empty reply is `0`, with nothing to free.
//!
//! Tarkka copies a request or reply out of the plugin's memory before reading it, so another of
//! the plugin's threads changing it meanwhile can't change what Tarkka reads.
//!
//! A reactor's `_initialize`, when there is one, runs before anything else. Tarkka makes its
//! calls from one thread, one at a time, and doesn't call the plugin while the plugin calls it.
//!
//! # Threads
//!
//! A plugin built for `wasm32-wasip1-threads` imports its memory, shared, and `wasi.thread-spawn`,
//! as [wasi-threads](https://github.com/WebAssembly/wasi-threads) says. Each thread it starts is
//! another instance of the module, sharing the memory, which starts at `wasi_thread_start`. Each
//! thread has WASI files of its own, so a file one thread opens can't be used from another. When
//! any thread traps, every one stops, and the plugin with them.
//!
//! WASI says a plugin has one core, so a plugin sizes its thread pools by the
//! [`calls::Start::threads`] Tarkka sends instead. It can start a few times that many threads,
//! past which starting another fails.
//!
//! # Changing the protocol
//!
//! A new call goes at the end of its list, as does a new value of an enum, as postcard numbers
//! them in order. Any change bumps [`VERSION`].

#[cfg(feature = "guest")]
pub mod guest;

use std::ops::Range;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The protocol's version, which a plugin exports as `tarkka_protocol`.
pub const VERSION: u32 = 2;

/// The names in the calling convention.
pub mod abi {
    /// Where the plugin's import of [`HOST_CALL`] is from.
    pub const IMPORT_MODULE: &str = "tarkka";
    /// `call(ptr: u32, len: u32) -> u64`, the plugin's import.
    pub const HOST_CALL: &str = "call";
    /// `() -> u32`.
    pub const PROTOCOL: &str = "tarkka_protocol";
    /// `(len: u32) -> u32`.
    pub const ALLOC: &str = "tarkka_alloc";
    /// `(ptr: u32, len: u32)`.
    pub const FREE: &str = "tarkka_free";
    /// `(ptr: u32, len: u32) -> u64`.
    pub const CALL: &str = "tarkka_call";
    /// A reactor's initializer, which runs first.
    pub const INITIALIZE: &str = "_initialize";
    /// `(thread: i32, start: i32)`, where a thread the plugin started begins.
    pub const THREAD_START: &str = "wasi_thread_start";

    /// Where a reply is, as the convention returns it.
    pub fn pack(ptr: u32, len: u32) -> u64 {
        (u64::from(ptr) << 32) | u64::from(len)
    }

    /// The pointer and length [`pack`] packed.
    pub fn unpack(packed: u64) -> (u32, u32) {
        ((packed >> 32) as u32, packed as u32)
    }
}

/// A request, from either side, and what answers it.
pub trait Call: Serialize + DeserializeOwned {
    type Reply: Serialize + DeserializeOwned;
}

/// Encodes a request or reply.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("every value in the protocol has a known length")
}

/// Decodes a request or reply, which must be all of `bytes`.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(DecodeError::Postcard)?;
    if !rest.is_empty() {
        return Err(DecodeError::Trailing(rest.len()));
    }
    Ok(value)
}

/// Why bytes aren't what the protocol says.
#[derive(Debug)]
pub enum DecodeError {
    Postcard(postcard::Error),
    /// The value ended before the bytes did, with this many left.
    Trailing(usize),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Postcard(error) => write!(f, "{error}"),
            Self::Trailing(count) => write!(f, "{count} bytes were left over"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// A server a plugin started, numbered by the plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ServerId(pub u32);

/// A file a server opened, numbered by the plugin. No two of a plugin's servers share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DocumentId(pub u32);

/// A `usize` offset as the protocol's `u32`. Tarkka never sends text past 4 GiB.
fn wire(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

/// A half-open range of bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self {
            start: wire(start),
            end: wire(end),
        }
    }

    /// The empty span at `offset`.
    pub fn at(offset: usize) -> Self {
        Self::new(offset, offset)
    }

    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }

    pub fn len(self) -> usize {
        self.end.saturating_sub(self.start) as usize
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }

    /// Whether `offset` is in it, counting its end, as a cursor just past a word is on it.
    pub fn touches(self, offset: usize) -> bool {
        self.range().contains(&offset) || offset == self.end as usize
    }

    /// Whether the two share a byte, or one is empty and touches the other.
    pub fn overlaps(self, other: Span) -> bool {
        (self.start < other.end && other.start < self.end)
            || (self.is_empty() && other.touches(self.start as usize))
            || (other.is_empty() && self.touches(other.start as usize))
    }
}

impl From<Range<usize>> for Span {
    fn from(range: Range<usize>) -> Self {
        Self::new(range.start, range.end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub span: Span,
    pub severity: Severity,
    pub message: String,
    /// What reported it, such as `javac` or an inspection's name.
    pub source: Option<String>,
}

impl Diagnostic {
    pub fn new(span: Span, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            span,
            severity,
            message: message.into(),
            source: None,
        }
    }

    pub fn error(span: Span, message: impl Into<String>) -> Self {
        Self::new(span, Severity::Error, message)
    }

    pub fn warning(span: Span, message: impl Into<String>) -> Self {
        Self::new(span, Severity::Warning, message)
    }

    pub fn information(span: Span, message: impl Into<String>) -> Self {
        Self::new(span, Severity::Information, message)
    }

    pub fn hint(span: Span, message: impl Into<String>) -> Self {
        Self::new(span, Severity::Hint, message)
    }

    /// Says what reported it.
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }
}

/// Something a server says about its worktree in Tarkka's title bar, such as that the project's
/// build failed, and what the user can do about it there. Tarkka draws it in its own style, after
/// the server's name, and decides where.
///
/// Tarkka leaves characters that show nothing, such as control characters, out of labels, and puts
/// `\u{fffd}` in their place in a description. Made with [`Self::new`], as it may say more later.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleBarItem {
    /// A word or a few, such as "Build failed", as plain text on one line. An item whose label is
    /// blank isn't shown.
    pub label: String,
    /// What it leads with, or `None` for its tone's own.
    pub icon: Option<ItemIcon>,
    pub tone: ItemTone,
    /// Markdown that a click on it shows, such as what the user can do about it and then what the
    /// build said. Only links to web pages and mail addresses work, and an image shows as a link to
    /// it.
    ///
    /// Text it quotes, such as a build's output, goes in a block of code, as `guest::code_block`
    /// makes, so nothing in it is taken for Markdown.
    pub description: Option<String>,
    /// Buttons beside the item's label once a click shows it, in order.
    pub actions: Vec<ItemAction>,
}

impl TitleBarItem {
    /// How many items Tarkka takes from a server at once.
    pub const MOST: usize = 8;
    /// How long an item's ID or an action's can be, in bytes. Tarkka shows none with a longer one.
    pub const LONGEST_ID: usize = 256;
    /// How much of a label Tarkka shows, in characters.
    pub const LONGEST_LABEL: usize = 40;
    /// How much of a description Tarkka shows, in characters.
    pub const LONGEST_DESCRIPTION: usize = 10_000;
    /// How many of an item's actions Tarkka shows.
    pub const MOST_ACTIONS: usize = 3;

    /// `label` in a neutral tone.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            tone: ItemTone::Neutral,
            description: None,
            actions: Vec::new(),
        }
    }

    /// `label` as a warning, for what keeps the server from doing all it could.
    pub fn warning(label: impl Into<String>) -> Self {
        Self {
            tone: ItemTone::Warning,
            ..Self::new(label)
        }
    }

    /// `label` as an error, for what keeps the server from being of use.
    pub fn error(label: impl Into<String>) -> Self {
        Self {
            tone: ItemTone::Error,
            ..Self::new(label)
        }
    }

    pub fn with_icon(mut self, icon: ItemIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Says more in Markdown, as [`Self::description`] describes.
    pub fn with_description(mut self, markdown: impl Into<String>) -> Self {
        self.description = Some(markdown.into());
        self
    }

    /// Adds a button named `label`, whose click [`calls::ActOnTitleBarItem`] brings back as `id`.
    pub fn with_action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.actions.push(ItemAction {
            id: id.into(),
            label: label.into(),
        });
        self
    }
}

/// Something the user can click on a [`TitleBarItem`], such as "Retry build".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemAction {
    /// The plugin's name for it, which tells it from the item's others.
    pub id: String,
    /// What the button says, as plain text on one line, of which Tarkka shows as much as of an
    /// item's label. An action whose label is blank isn't shown.
    pub label: String,
}

/// How a [`TitleBarItem`] is colored, which also puts errors first and then warnings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemTone {
    Neutral,
    Warning,
    Error,
}

/// What a [`TitleBarItem`] is about, which picks its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemIcon {
    Build,
    /// A library the project uses, or a class library such as a JDK's.
    Library,
    /// An index the server keeps.
    Index,
    File,
    Folder,
    Network,
    Tests,
    /// Which version of something is in use.
    Version,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InlayHintKind {
    /// An inferred type, such as `: List<String>` after a variable.
    Type,
    /// A parameter's name, before the argument it names.
    Parameter,
    Other,
}

/// Text the editor shows at one offset without it being in the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlayHint {
    pub offset: u32,
    /// What shows, with any padding wanted included.
    pub label: String,
    pub kind: InlayHintKind,
    /// The whole label, when `label` shortens it.
    pub tooltip: Option<String>,
}

impl InlayHint {
    pub fn new(offset: usize, label: impl Into<String>, kind: InlayHintKind) -> Self {
        Self {
            offset: wire(offset),
            label: label.into(),
            kind,
            tooltip: None,
        }
    }

    /// An inferred type at `offset`.
    pub fn type_hint(offset: usize, label: impl Into<String>) -> Self {
        Self::new(offset, label, InlayHintKind::Type)
    }

    /// A parameter's name, before the argument at `offset`.
    pub fn parameter(offset: usize, label: impl Into<String>) -> Self {
        Self::new(offset, label, InlayHintKind::Parameter)
    }

    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hover {
    /// The symbol it's about.
    pub span: Option<Span>,
    /// Markdown, with code in fenced blocks.
    pub markdown: String,
}

impl Hover {
    pub fn new(markdown: impl Into<String>) -> Self {
        Self {
            span: None,
            markdown: markdown.into(),
        }
    }

    /// Says which symbol it's about.
    pub fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }
}

/// A change to a file: its bytes in `span` replaced with `text`.
///
/// Edits come in lists, which every call reads the same way: each span is in the text as it was
/// before any of them, and they're in order and don't overlap, so none moves another. Apply a
/// list with [`Edit::apply_all`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub span: Span,
    pub text: String,
}

impl Edit {
    pub fn new(span: Span, text: impl Into<String>) -> Self {
        Self {
            span,
            text: text.into(),
        }
    }

    /// Applies `edits`, each of whose spans is in `text` as it was before any of them, to `text`.
    /// Edits out of order, overlapping, or not between characters mean the copy isn't the one
    /// they were made for, and `text` is left as it was.
    pub fn apply_all(edits: &[Edit], text: &mut String) -> Result<(), String> {
        let mut end = 0;
        for edit in edits {
            let range = edit.span.range();
            if range.start < end
                || range.start > range.end
                || !text.is_char_boundary(range.start)
                || !text.is_char_boundary(range.end)
            {
                return Err(format!(
                    "an edit of {range:?} doesn't fit a text of {} bytes after the edits before it",
                    text.len()
                ));
            }
            end = range.end;
        }
        // From the last, so each span is still where it was.
        for edit in edits.iter().rev() {
            text.replace_range(edit.span.range(), &edit.text);
        }
        Ok(())
    }

    /// Applies it alone to `text`. A span that isn't in it, or doesn't fall between characters,
    /// means the copy isn't the one it was made for.
    pub fn apply(&self, text: &mut String) -> Result<(), String> {
        let range = self.span.range();
        if range.start > range.end
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Err(format!(
                "an edit of {range:?} doesn't fit a text of {} bytes",
                text.len()
            ));
        }
        text.replace_range(range, &self.text);
        Ok(())
    }
}

/// A file a server and Tarkka both know.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileRef {
    /// One in the worktree, by its path relative to it.
    Worktree(String),
    /// One the server supplies.
    Supplied(Supplied),
}

/// A file that's in no worktree, whose text the server gives when Tarkka asks for it with
/// [`calls::SuppliedText`], such as the source of a library's class or declarations the server
/// wrote for it. Tarkka shows it only to read, and says it isn't in the project.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Supplied {
    /// What the server knows it by, which Tarkka only gives back. It should name the same text for
    /// as long as Tarkka runs, even to a server started since with other options, so what the text
    /// depends on, such as the JDK it's from, belongs in it.
    pub id: String,
    /// What it's called, such as `String.java`. Tarkka picks its syntax and icon by it, as it does
    /// by a file's name, and shows only what's after its last `/`.
    pub name: String,
    /// Where it's from, for the user to read beside its name, such as `java.base, JDK 21`.
    pub from: String,
}

/// Where a symbol is defined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub file: FileRef,
    /// The byte its name starts at: in Tarkka's copy of a worktree's file when it's open there, or
    /// else the file on disk, and in the text the server supplies for one it supplies.
    pub offset: u32,
}

impl Location {
    /// In the worktree's file at `path`.
    pub fn new(path: impl Into<String>, offset: usize) -> Self {
        Self {
            file: FileRef::Worktree(path.into()),
            offset: wire(offset),
        }
    }

    /// In a file the server supplies.
    pub fn supplied(file: Supplied, offset: usize) -> Self {
        Self {
            file: FileRef::Supplied(file),
            offset: wire(offset),
        }
    }
}

/// A place in a file: its bytes in `span`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// Relative to the worktree.
    pub path: String,
    /// In Tarkka's copy of the file when it's open there, or else the file on disk.
    pub span: Span,
}

impl Reference {
    pub fn new(path: impl Into<String>, span: Span) -> Self {
        Self {
            path: path.into(),
            span,
        }
    }
}

/// Changes to one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEdit {
    /// Relative to the worktree.
    pub path: String,
    /// In Tarkka's copy of the file when it's open there, or else the file on disk, as
    /// [`Edit`] says lists are.
    pub edits: Vec<Edit>,
}

impl FileEdit {
    pub fn new(path: impl Into<String>, edits: Vec<Edit>) -> Self {
        Self {
            path: path.into(),
            edits,
        }
    }
}

/// What a completion is, which picks its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompletionKind {
    Keyword,
    Class,
    Interface,
    Enum,
    EnumMember,
    TypeParameter,
    Function,
    Method,
    Constructor,
    Field,
    Property,
    Variable,
    Constant,
    Module,
    Snippet,
    Other,
}

/// A way to finish what's being typed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    /// What the list shows, such as `toString()`.
    pub label: String,
    pub kind: CompletionKind,
    /// What the list shows beside it, such as its type or where it's from.
    pub detail: Option<String>,
    /// Markdown shown while it's chosen.
    pub documentation: Option<String>,
    /// What choosing it does: usually the word typed so far replaced with the name.
    pub edit: Edit,
    /// Other changes to the same file, such as an import added. With `edit`, they're a list as
    /// [`Edit`] says, in the text as it was asked about, though `edit` can be anywhere in it.
    pub more_edits: Vec<Edit>,
    /// What the list sorts by, when not `label`.
    pub sort_text: Option<String>,
    /// What the typed word is matched against, when not `label`.
    pub filter_text: Option<String>,
}

impl Completion {
    /// `label`, which replaces `span` when chosen.
    pub fn new(label: impl Into<String>, kind: CompletionKind, span: Span) -> Self {
        let label = label.into();
        Self {
            edit: Edit {
                span,
                text: label.clone(),
            },
            label,
            kind,
            detail: None,
            documentation: None,
            more_edits: Vec::new(),
            sort_text: None,
            filter_text: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_documentation(mut self, markdown: impl Into<String>) -> Self {
        self.documentation = Some(markdown.into());
        self
    }

    /// Inserts `text` rather than the label.
    pub fn inserting(mut self, text: impl Into<String>) -> Self {
        self.edit.text = text.into();
        self
    }

    /// `edit` and `more_edits` in order, as one list [`Edit::apply_all`] applies.
    pub fn edits(&self) -> Vec<Edit> {
        let mut edits = self.more_edits.clone();
        // After every edit that ends by its start, so an insertion where it starts goes first.
        let at = edits.partition_point(|edit| edit.span.end <= self.edit.span.start);
        edits.insert(at, self.edit.clone());
        edits
    }
}

/// What clicking a code lens does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LensAction {
    /// Lists the references to the symbol at `offset` in the same file, as [`calls::References`]
    /// finds them.
    References { offset: u32 },
    /// Goes to a place, such as the method a lens says this one overrides.
    GoTo(Location),
}

impl LensAction {
    /// Lists the references to the symbol at `offset`.
    pub fn references(offset: usize) -> Self {
        Self::References {
            offset: wire(offset),
        }
    }
}

/// A line of text the editor shows above a line of code, such as "3 usages".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLens {
    /// An offset on the line it's above, such as the start of the name it's about.
    pub offset: u32,
    pub title: String,
    /// What clicking it does, or `None` when it only says something.
    pub action: Option<LensAction>,
}

impl CodeLens {
    pub fn new(offset: usize, title: impl Into<String>) -> Self {
        Self {
            offset: wire(offset),
            title: title.into(),
            action: None,
        }
    }

    pub fn with_action(mut self, action: LensAction) -> Self {
        self.action = Some(action);
        self
    }
}

/// How a name or word is colored. Tarkka's syntax colors keywords, literals and punctuation
/// already, so a server can leave them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenRole {
    Keyword,
    String,
    Number,
    Comment,
    Type,
    AbstractClass,
    Interface,
    Enum,
    Function,
    FunctionCall,
    Method,
    StaticMethod,
    AbstractMethod,
    MethodCall,
    Variable,
    Parameter,
    Property,
    Constant,
    Annotation,
    TypeParameter,
    Operator,
    Plain,
    Tag,
    TagAttribute,
    TagValue,
    CapturedVariable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub span: Span,
    pub role: TokenRole,
}

impl Token {
    pub fn new(span: Span, role: TokenRole) -> Self {
        Self { span, role }
    }
}

/// The kinds of folder a `[[folder]]` in `plugin.toml` can ask for, as [`LentFolder::kind`] and
/// [`calls::Start`]'s `folders_off` name them. They're strings, so a newer Tarkka can lend a kind
/// a plugin built before it doesn't know.
pub mod folder_kind {
    /// Every JDK installed, each in a folder of its own.
    pub const JDKS: &str = "jdks";
    /// Maven's local repository.
    pub const MAVEN_REPOSITORY: &str = "maven-repository";
    /// The dependencies Gradle downloaded.
    pub const GRADLE_CACHES: &str = "gradle-caches";
}

/// The kinds of permission a `[[permission]]` in `plugin.toml` asks for, which Tarkka grants only
/// to a plugin it trusts.
pub mod permission_kind {
    /// Downloading files over HTTPS, through [`host::Download`](crate::host::Download).
    pub const NETWORK: &str = "network";
    /// Running the worktree's own build tool in a sandbox, through
    /// [`host::RunGradle`](crate::host::RunGradle) and [`host::RunMaven`](crate::host::RunMaven).
    pub const BUILD_TOOLS: &str = "build-tools";
}

/// Where a server sees a folder it can write that belongs to its worktree alone, for what it can
/// make again, such as an index. It stays between runs of Tarkka, until the worktree is gone.
/// Every worktree's server shares `/data` instead. Two servers of one worktree may use it at once,
/// as when two windows have it open.
pub const WORKTREE_DATA: &str = "/worktree-data";

/// Holds the files and folders outside the worktree that the user chose for a server's `paths`
/// options, each where its [`ChosenPath`] says.
pub const LENT: &str = "/lent";

/// Where a server with the `build-tools` permission sees what its builds made, read-only. None is
/// there without the permission.
pub mod build_folder {
    /// The worktree's own: `project`, the copy of the worktree a build runs in, `files`, those the
    /// last [`host::RunGradle`](crate::host::RunGradle) or
    /// [`host::RunMaven`](crate::host::RunMaven) gave, and `out`, which starts empty and is
    /// for what the build writes for the plugin. They stay between runs of Tarkka.
    pub const WORKTREE: &str = "/build/worktree";
    /// The one every worktree of the repository shares, with Gradle's home in `home`, where the
    /// libraries it downloads are.
    pub const GRADLE: &str = "/build/gradle";
    /// The one every worktree of the repository shares, with Maven's local repository in
    /// `repository`, where the libraries it downloads are, and those it took from the user's own.
    pub const MAVEN: &str = "/build/maven";
}

/// A file a plugin gives a build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildFile {
    /// Its path in the build folder's `files`, such as `model.gradle` or `probe/1-main/pom.xml`:
    /// plain names separated by `/`, which every system can have, and which don't lead out of
    /// it. The folders in it are made.
    pub name: String,
    pub contents: Vec<u8>,
}

/// Why a build didn't succeed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildError {
    /// The plugin doesn't have the `build-tools` permission.
    NotAllowed,
    /// The worktree has no `gradle/wrapper/gradle-wrapper.jar`, which is what's run.
    NoWrapper,
    /// No JDK here can run the Gradle or Maven the worktree uses, or the one the call names can't,
    /// with a sentence saying which could.
    NoJdk(String),
    /// It couldn't be run, or it failed, with what it said was wrong.
    Failed(String),
    /// The worktree names no Maven and none is installed, or the one it names couldn't be
    /// downloaded, with a sentence saying which.
    NoMaven(String),
}

/// A permission `plugin.toml` asks for, and whether the server has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedPermission {
    /// One of [`permission_kind`]'s.
    pub kind: String,
    /// `None` when it's granted. Otherwise one or more whole sentences saying why, and what the
    /// user can do to grant it, such as which switch in Settings turns it on, for the server to
    /// show them as they are.
    pub withheld: Option<String>,
}

/// Why a file couldn't be downloaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadError {
    /// The server said there's nothing there, or that it's kept out, as 401, 403, 404 or 410,
    /// which it will likely say again. Tarkka never sends credentials, so a server keeping it out
    /// has nothing for it, and some, such as JitPack, answer 401 for what they don't have.
    NotFound,
    /// It isn't a plain HTTPS URL, or it leads to an address on this machine or its network,
    /// directly or by a redirect.
    Refused,
    /// The plugin doesn't have the `network` permission.
    NotAllowed,
    /// It's larger than Tarkka downloads in one file, 128 MiB, or than fits in the reply with the
    /// others, which together may be up to 192 MiB.
    TooLarge,
    /// It couldn't be downloaded for now, as when offline, or the server failed, with why. It
    /// may work another time.
    Failed(String),
}

/// A folder lent to a server for a `[[folder]]` in `plugin.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LentFolder {
    /// The kind the manifest asked for, one of [`folder_kind`]'s.
    pub kind: String,
    /// Where the server sees it: the manifest's `guest`, or, for a kind with many, such as
    /// `jdks`, a folder in it named for each, such as `/jdks/jdk-21.0.2`.
    pub guest: String,
}

/// One of a server's options, as `plugin.toml` declares them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionValue {
    pub key: String,
    pub value: Chosen,
}

/// What the user chose for an option, as its `kind` in `plugin.toml` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chosen {
    /// The value of one of its choices, for a `choice`.
    Choice(String),
    /// For a `jdk`.
    Jdk(ChosenJdk),
    /// What the user typed, for `strings`, in their order.
    Strings(Vec<String>),
    /// Files and folders, for `paths`, in the user's order.
    Paths(Vec<ChosenPath>),
}

/// Which JDK the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChosenJdk {
    /// The plugin chooses.
    Any,
    /// The one lent under this name, such as `jdk-21.0.2` for the one at `/jdks/jdk-21.0.2`, which
    /// [`host::RunGradle`](crate::host::RunGradle) and [`host::RunMaven`](crate::host::RunMaven)
    /// also call it.
    Named(String),
    /// One that isn't lent, with the path it had on this machine: it's gone, the user turned the
    /// `jdks` folders off, or the sandbox can't read it.
    Missing(String),
}

/// A file or folder the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenPath {
    /// As the user gave it: relative to the worktree, or anywhere on this machine.
    pub path: String,
    /// Where the server sees it: in `/workspace` for one in the worktree, which may not be there,
    /// or else read-only in [`LENT`], ending in the name it has on this machine. A file outside
    /// the worktree is a copy, made as the server starts. Otherwise a whole sentence saying why
    /// it isn't lent, for the server to show as it is.
    pub guest: Result<String, String>,
}

/// Why a file couldn't be read or a folder listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileError {
    /// There's nothing at the path.
    NotFound,
    /// The path isn't in a folder Tarkka lends the plugin, or leads out of one, as through `..`
    /// or a link.
    Refused,
    /// The system couldn't read it, with why.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Error,
    Warning,
    Info,
    Debug,
}

/// Declares a list of calls: a struct for each, the `Request` enum that carries any of them, and
/// a `Handler` trait with a method answering each.
macro_rules! calls {
    ($(
        $(#[$meta:meta])*
        $method:ident => $name:ident { $($(#[$field_meta:meta])* $field:ident: $type:ty),* $(,)? }
            -> $reply:ty;
    )*) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
            pub struct $name { $($(#[$field_meta])* pub $field: $type),* }

            impl $crate::Call for $name {
                type Reply = $reply;
            }

            impl From<$name> for Request {
                fn from(call: $name) -> Self {
                    Self::$name(call)
                }
            }
        )*

        /// Any one of the calls.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub enum Request {
            $($name($name)),*
        }

        /// What answers each call.
        pub trait Handler {
            $(
                $(#[$meta])*
                #[allow(clippy::unused_unit, reason = "the reply is written the same way for each call")]
                fn $method(&mut self, call: $name) -> $reply;
            )*
        }

        impl Request {
            /// Answers this with `handler`, returning the encoded reply.
            pub fn answer<H: Handler + ?Sized>(self, handler: &mut H) -> Vec<u8> {
                match self {
                    $(Self::$name(call) => $crate::encode(&handler.$method(call)),)*
                }
            }
        }
    };
}

/// What Tarkka asks of a plugin.
///
/// Analysis comes from servers, as `[[language_server]]` tables in `plugin.toml` declare them.
/// Each runs for one worktree, which it sees read-only at `/workspace`, in an instance of the
/// plugin of its own. Between calls, Tarkka calls [`Work`] while that says more is waiting, so a
/// server can index or check in steps, or wait on its own threads.
pub mod calls {
    use super::*;

    calls! {
        /// Starts the server `plugin.toml` calls `id`, with a value for each of its options, or
        /// says why it can't. Tarkka shows the reason to the user.
        start => Start {
            id: String,
            options: Vec<OptionValue>,
            /// How many threads the server can keep busy: the machine's cores.
            threads: u32,
            /// Each folder lent for the `[[folder]]`s `plugin.toml` asks for. A kind with none on
            /// this machine lends nothing.
            folders: Vec<LentFolder>,
            /// The kinds `plugin.toml` asks for that the user turned off in Settings, which lend
            /// nothing either.
            folders_off: Vec<String>,
            /// Each permission `plugin.toml` asks for, and whether it's granted.
            permissions: Vec<AskedPermission>,
        } -> Result<ServerId, String>;

        /// Files in the worktree may have changed on disk, as by a checkout or another editor:
        /// the ones in `paths`, or any file when it's `None`. An open file's text is still the
        /// one [`Change`] last gave.
        ///
        /// Tarkka watches the worktree, and sends the paths that changed a moment after they
        /// stop changing, leaving out those in `.git`. A path can be a folder that was made,
        /// moved or removed, and then anything in it may have changed. It sends `None` when it
        /// can't tell which changed, as when the system missed some or too many changed at once,
        /// or when it can't watch the worktree, and then each time its window comes back to the
        /// front. A server should then check cheaply, as by modification time, rather than start
        /// over.
        files_changed => FilesChanged {
            server: ServerId,
            paths: Option<Vec<String>>,
        } -> ();

        /// Opens `file` in `language`, a language registry ID such as `java`, with `text` as the
        /// server's copy until it's closed, at `revision`. That's 0 the first time a server opens
        /// the file, and after that one more than the last revision it had, so diagnostics for its
        /// text before can't be taken for its text now. When a [`Change`] didn't fit, it's that
        /// change's revision.
        ///
        /// One the server supplies has the text [`SuppliedText`] gave. It never changes, isn't
        /// saved, and any diagnostics for it are ignored, but the server is asked about it as about
        /// any other. It can be one that a server started before this one supplied, which stays
        /// open when that one's options change, and a server that doesn't know it may refuse it.
        open => Open {
            server: ServerId,
            file: FileRef,
            language: String,
            text: String,
            revision: u64,
        } -> Result<DocumentId, String>;

        /// Does a step of background work, saying whether more is waiting. Tarkka stops calling
        /// it when it says no, until its next call.
        work => Work { server: ServerId } -> bool;

        /// Changes the server's copy of a file to its `revision`, by applying `edits`, a list as
        /// [`Edit`] says. When they don't fit its copy, the server says why, and Tarkka closes
        /// the file and opens it again with its whole text.
        change => Change {
            document: DocumentId,
            revision: u64,
            edits: Vec<Edit>,
        } -> Result<(), String>;

        /// The file on disk now matches the server's copy.
        saved => Saved { document: DocumentId } -> ();

        /// Tarkka closed the file. Its ID isn't used again.
        close => Close { document: DocumentId } -> ();

        /// What the server says about the symbol at `offset`.
        hover => Hover { document: DocumentId, offset: u32 } -> Result<Option<super::Hover>, String>;

        /// Where the symbol at `offset` is defined, in the worktree or a file the server supplies.
        definition => Definition {
            document: DocumentId,
            offset: u32,
        } -> Result<Option<Location>, String>;

        /// The hints in `span`, in order.
        inlay_hints => InlayHints {
            document: DocumentId,
            span: Span,
        } -> Result<Vec<InlayHint>, String>;

        /// The colors for the names and words in the lines `span` touches, in order and without
        /// overlaps.
        semantic_tokens => SemanticTokens {
            document: DocumentId,
            span: Span,
        } -> Result<Vec<Token>, String>;

        /// Ways to finish what's being typed at `offset`, best first. A server that doesn't
        /// complete answers none.
        completions => Completions {
            document: DocumentId,
            offset: u32,
        } -> Result<Vec<Completion>, String>;

        /// Every use of the symbol at `offset` in the worktree, and its declaration too when
        /// `declaration` is set.
        references => References {
            document: DocumentId,
            offset: u32,
            declaration: bool,
        } -> Result<Vec<Reference>, String>;

        /// The name at `offset` that renaming would change, or `None` when there's nothing
        /// there that can be renamed, such as a keyword or a library's class. Tarkka asks before
        /// it offers to rename.
        prepare_rename => PrepareRename {
            document: DocumentId,
            offset: u32,
        } -> Result<Option<Span>, String>;

        /// The changes that rename the symbol at `offset` to `name`, to every file it's used
        /// in, or why it can't be renamed to that, such as a name that's taken.
        rename => Rename {
            document: DocumentId,
            offset: u32,
            name: String,
        } -> Result<Vec<FileEdit>, String>;

        /// The code lenses on the lines `span` touches, in order.
        code_lenses => CodeLenses {
            document: DocumentId,
            span: Span,
        } -> Result<Vec<CodeLens>, String>;

        /// The whole text of a file the server supplies, by the `id` it gave in [`Supplied`], as
        /// when the user goes to a definition in it. Otherwise why there's none, which Tarkka
        /// shows to the user. Offsets in the file are in this text.
        supplied_text => SuppliedText { server: ServerId, id: String } -> Result<String, String>;

        /// The user clicked the action `action` of the item `item` in Tarkka's title bar, by the
        /// IDs [`host::SetTitleBarItem`] gave them. It says nothing more, and allows the plugin
        /// nothing it wasn't allowed before.
        ///
        /// Tarkka makes no other call until this returns, so work that takes a while goes on a
        /// thread. Changing the item, or showing [`host::Progress`], is what tells the user the
        /// click did something. Tarkka drops a click on an item or action that's gone by the time
        /// it would make the call.
        act_on_title_bar_item => ActOnTitleBarItem {
            server: ServerId,
            item: String,
            action: String,
        } -> ();
    }
}

/// What a plugin asks of Tarkka, from any of its threads.
pub mod host {
    use super::*;

    calls! {
        /// Writes `message` to Tarkka's log, with the plugin's name.
        log => Log { level: LogLevel, message: String } -> ();

        /// Every problem in the worktree's open file at `path`, as of the text it had at `revision`,
        /// replacing the ones published before.
        publish_diagnostics => PublishDiagnostics {
            path: String,
            revision: u64,
            diagnostics: Vec<Diagnostic>,
        } -> ();

        /// The analysis changed without an edit, such as when the project finished loading, so
        /// hints and tokens Tarkka asked for before are out of date.
        refresh => Refresh {} -> ();

        /// Work the server is doing that can take a while, such as indexing, which Tarkka shows
        /// in its title bar, or how that work is going now. `id` tells it from other work going on
        /// at once. `fraction` is how far along it is, from 0 to 1, when the server knows.
        progress => Progress {
            id: String,
            title: String,
            message: Option<String>,
            fraction: Option<f32>,
        } -> ();

        /// The work `id` names is done.
        progress_end => ProgressEnd { id: String } -> ();

        /// Every file under `folder`, such as `/workspace`, and in the folders under it, as paths
        /// relative to it. Folders named in `skip`, such as `.git` or `target`, are left out
        /// wherever they are, and so are links to folders. Much faster than listing each folder
        /// through WASI.
        list_files => ListFiles { folder: String, skip: Vec<String> }
            -> Result<Vec<String>, FileError>;

        /// The bytes of each file at `paths`, such as `/workspace/src/main.rs`, in order. Tarkka
        /// reads them in parallel, much faster than reading each through WASI. The reply holds
        /// them all at once, so a plugin reading a whole project asks for a few hundred files at a
        /// time.
        read_files => ReadFiles { paths: Vec<String> } -> Vec<Result<Vec<u8>, FileError>>;

        /// The bytes at each of `urls`, plain HTTPS URLs, in order, for a plugin with the
        /// `network` permission. Tarkka downloads several at once, and other calls go on
        /// meanwhile. It follows redirects, but only to HTTPS, and never to an address on this
        /// machine or its network. It sends nothing that says who the user is or what project
        /// it's for, no cookies or credentials among it. The reply holds every file at once, so
        /// a plugin downloading many asks for a few at a time.
        download => Download { urls: Vec<String> } -> Vec<Result<Vec<u8>, DownloadError>>;

        /// Runs the worktree's Gradle wrapper with `args`, for a plugin with the `build-tools`
        /// permission, and answers once it ends, while other calls go on. In `args`, `{build}`
        /// stands for the path the build knows the [`build_folder::WORKTREE`](crate::build_folder::WORKTREE)
        /// folder by, such as in `--init-script {build}/files/model.gradle`.
        ///
        /// It runs in a sandbox of its own, in a copy of the worktree without what Git ignores
        /// and without the repository, with a Gradle home of the repository's own. It can reach
        /// the internet, but read nothing else of the user's, such as the credentials in their
        /// `gradle.properties`. One build of a worktree runs at a time.
        ///
        /// `jdk` names the JDK it runs on, as [`ChosenJdk::Named`] does. With `None`, Tarkka
        /// chooses one that runs the wrapper's Gradle.
        run_gradle => RunGradle {
            files: Vec<BuildFile>,
            args: Vec<String>,
            jdk: Option<String>,
        } -> Result<(), BuildError>;

        /// Runs Maven with `args`, as [`RunGradle`] runs Gradle: in the same sandbox and copy of the
        /// worktree, with `{build}` in `args` replaced the same way. Its local repository is one
        /// of the repository's own, at
        /// [`build_folder::MAVEN`](crate::build_folder::MAVEN), which it fills from the user's as
        /// well as from the internet. It reads the project's `.mvn`, but never the user's
        /// `settings.xml`.
        ///
        /// It's the Maven `.mvn/wrapper/maven-wrapper.properties` names, or one installed here
        /// when there's no such file. It runs in the top of the worktree's copy, on the project
        /// there unless `args` name another, as `-f {build}/files/probe/pom.xml` does.
        run_maven => RunMaven {
            files: Vec<BuildFile>,
            args: Vec<String>,
            jdk: Option<String>,
        } -> Result<(), BuildError>;

        /// Shows `item` in Tarkka's title bar while the user has the server's worktree open, or
        /// shows it in place of the one that has its `id`, which tells it from the server's
        /// others. It stays until [`RemoveTitleBarItem`], or until the server stops.
        ///
        /// It's for what lasts, such as a build that failed. Work going on is [`Progress`], and a
        /// problem in one file a [`Diagnostic`]. While a server has [`TitleBarItem::MOST`], a new
        /// one isn't shown.
        set_title_bar_item => SetTitleBarItem { id: String, item: TitleBarItem } -> ();

        /// Takes the item `id` names off the title bar, if it's there.
        remove_title_bar_item => RemoveTitleBarItem { id: String } -> ();
    }
}

#[cfg(test)]
mod tests;
