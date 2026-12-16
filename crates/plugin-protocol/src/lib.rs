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
pub const VERSION: u32 = 1;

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

/// Where a symbol is defined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// Relative to the worktree.
    pub path: String,
    /// The byte its name starts at, in Tarkka's copy of the file when it's open there, or else
    /// the file on disk.
    pub offset: u32,
}

impl Location {
    pub fn new(path: impl Into<String>, offset: usize) -> Self {
        Self {
            path: path.into(),
            offset: wire(offset),
        }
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

/// One of a server's options, as `plugin.toml` declares them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionValue {
    pub key: String,
    pub value: String,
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
        } -> Result<ServerId, String>;

        /// Files in the worktree may have changed on disk, as by a checkout or another editor:
        /// the ones in `paths`, or any file when it's `None`. An open file's text is still the
        /// one [`Change`] last gave.
        ///
        /// Tarkka sends `None` whenever its window comes back to the front, so a server should
        /// check cheaply, as by modification time, rather than start over.
        files_changed => FilesChanged {
            server: ServerId,
            paths: Option<Vec<String>>,
        } -> ();

        /// Opens the file at `path` in `language`, a language registry ID such as `java`, with
        /// `text` as the server's copy until it's closed. This is revision 0.
        open => Open {
            server: ServerId,
            path: String,
            language: String,
            text: String,
        } -> Result<DocumentId, String>;

        /// Does a step of background work, saying whether more is waiting. Tarkka stops calling
        /// it when it says no, until its next call.
        work => Work { server: ServerId } -> bool;

        /// Replaces the server's copy of a file with `text`, its `revision`.
        change => Change {
            document: DocumentId,
            revision: u64,
            text: String,
        } -> ();

        /// The file on disk now matches the server's copy.
        saved => Saved { document: DocumentId } -> ();

        /// Tarkka closed the file. Its ID isn't used again.
        close => Close { document: DocumentId } -> ();

        /// What the server says about the symbol at `offset`.
        hover => Hover { document: DocumentId, offset: u32 } -> Result<Option<super::Hover>, String>;

        /// Where the symbol at `offset` is defined, when that's in the worktree.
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
    }
}

/// What a plugin asks of Tarkka, from any of its threads.
pub mod host {
    use super::*;

    calls! {
        /// Writes `message` to Tarkka's log, with the plugin's name.
        log => Log { level: LogLevel, message: String } -> ();

        /// Every problem in the open file at `path`, as of the text it had at `revision`,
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl calls::Handler for Echo {
        fn start(&mut self, call: calls::Start) -> Result<ServerId, String> {
            Err(call.id)
        }
        fn files_changed(&mut self, _: calls::FilesChanged) {}
        fn open(&mut self, _: calls::Open) -> Result<DocumentId, String> {
            Ok(DocumentId(7))
        }
        fn work(&mut self, _: calls::Work) -> bool {
            true
        }
        fn change(&mut self, _: calls::Change) {}
        fn saved(&mut self, _: calls::Saved) {}
        fn close(&mut self, _: calls::Close) {}
        fn hover(&mut self, call: calls::Hover) -> Result<Option<Hover>, String> {
            Ok(Some(Hover {
                span: None,
                markdown: call.offset.to_string(),
            }))
        }
        fn definition(&mut self, _: calls::Definition) -> Result<Option<Location>, String> {
            Ok(None)
        }
        fn inlay_hints(&mut self, _: calls::InlayHints) -> Result<Vec<InlayHint>, String> {
            Ok(Vec::new())
        }
        fn semantic_tokens(&mut self, _: calls::SemanticTokens) -> Result<Vec<Token>, String> {
            Ok(Vec::new())
        }
    }

    /// Sends `call` through its encoding to [`Echo`], as Tarkka and a plugin would.
    fn round_trip<C: Call + Into<calls::Request>>(call: C) -> C::Reply {
        let request: calls::Request = decode(&encode(&call.into())).unwrap();
        decode(&request.answer(&mut Echo)).unwrap()
    }

    #[test]
    fn a_call_is_answered_with_its_own_reply() {
        let started = round_trip(calls::Start {
            id: "java".into(),
            options: vec![OptionValue {
                key: "jdk".into(),
                value: "21".into(),
            }],
            threads: 16,
        });
        assert_eq!(started, Err("java".into()));
        let hover = round_trip(calls::Hover {
            document: DocumentId(7),
            offset: 42,
        });
        assert_eq!(hover.unwrap().unwrap().markdown, "42");
        assert!(round_trip(calls::Work {
            server: ServerId(1)
        }));
    }

    #[test]
    fn a_reply_with_nothing_to_say_is_no_bytes() {
        assert!(encode(&()).is_empty());
        decode::<()>(&[]).unwrap();
    }

    #[test]
    fn bytes_past_the_value_are_refused() {
        let mut bytes = encode(&calls::Request::from(calls::Saved {
            document: DocumentId(1),
        }));
        bytes.push(0);
        assert!(matches!(
            decode::<calls::Request>(&bytes),
            Err(DecodeError::Trailing(1))
        ));
    }

    #[test]
    fn spans_convert_and_compare() {
        let span = Span::from(2..5);
        assert_eq!(span.range(), 2..5);
        assert_eq!(span.len(), 3);
        assert!(span.touches(5) && !span.touches(6));
        assert!(span.overlaps(Span::new(4, 9)));
        assert!(!span.overlaps(Span::new(5, 9)));
        assert!(span.overlaps(Span::at(3)));
        assert!(Span::at(7).is_empty());
        assert_eq!(Span::at(usize::MAX).start, u32::MAX);
    }

    #[test]
    fn constructors_fill_the_optional_fields() {
        let diagnostic = Diagnostic::warning(Span::new(0, 1), "unused").with_source("javac");
        assert_eq!(diagnostic.severity, Severity::Warning);
        assert_eq!(diagnostic.source.as_deref(), Some("javac"));
        let hint = InlayHint::parameter(4, "name: ").with_tooltip("String name");
        assert_eq!((hint.offset, hint.kind), (4, InlayHintKind::Parameter));
        assert_eq!(
            Hover::new("x").with_span(Span::at(1)).span,
            Some(Span::at(1))
        );
    }

    #[test]
    fn where_a_reply_is_packs_into_one_number() {
        assert_eq!(abi::unpack(abi::pack(0xdead_beef, 12)), (0xdead_beef, 12));
    }
}
