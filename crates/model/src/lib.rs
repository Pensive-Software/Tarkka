//! Application state, and the traits that I/O backends implement for it.

mod backend;
mod changes;
mod claims;
mod clock;
mod config;
mod conflict;
mod countdown;
mod desktop;
mod diff;
mod digest;
mod document;
mod emulator;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod generation;
mod git;
mod git_problem;
mod language_server;
mod load;
mod notice;
mod notices;
mod project_file;
mod projects;
mod pty;
mod pull_request;
mod queue;
mod recent;
mod review;
mod runs;
mod saved_review;
mod terminal;
mod terminals;
mod toml_file;
mod unmerged;
mod worktree_files;

pub use backend::{Backend, Failure};
pub use changes::{
    Base, Changes, Commit, FileChange, FileKey, FileStatus, InProgress, Merging, Rebasing, Source,
    Staging, Stash, Symbol, SymbolKind, Upstream, short_sha,
};
pub use claims::{Claim, Claims};
pub use config::{ConfigBackend, ConfigEvent, ConfigFiles};
pub use conflict::{Conflict, ConflictSide, conflicts, taking};
pub use countdown::Countdown;
pub use desktop::Desktop;
pub use diff::{
    ChangedLines, FileOrigin, FileSource, FileVersions, LineDiff, Version, changed_words,
};
pub use digest::sha256;
pub use document::{
    Document, DocumentEvent, DocumentSide, DocumentSnapshot, LinesStamp, SyntaxViewport,
};
pub use emulator::Emulator;
pub(crate) use generation::Ticket;
pub use git::{
    ChangedFile, Checkout, ConflictSides, Earlier, GitBackend, Identity, Merged, Prompts,
    Reconcile, Repository, Restore, Restored, remote_key,
};
pub use git_problem::{GitProblem, GitVersion, Platform};
pub use language::{Comment, LanguageHint, TokenRole, TokenSpan, highlight};
pub use language_server::{
    Definition, Diagnostic, DiagnosticSeverity, FileEvent, Hover, InlayHint, InlayHintKind,
    LanguageGroup, LanguageServerBackend, LanguageSession, Reply, ServerOption, ServerOptions,
    ServerProvider, SessionFile, Stamped, Started, Starting,
};
pub use load::Load;
pub use notice::{FixtureGap, Notice, Origin, Severity};
pub use notices::{Held, Notices};
pub use project_file::{PROJECT_FILE, ProjectFile, Rename, RunConfig, RunKind};
pub use projects::{
    Amended, Branch, ConflictDocuments, Discarded, Finished, GitWork, Opened, Opening, Operation,
    PROJECT_THEMES, Project, ProjectId, Projects, ProjectsEvent, RemoteBranch, ServerChoices,
    Tracking, Trust, TrustedRepositories, UNDO_FOR, Work, WorkKind, Worktree, WorktreeState,
    stash_conflicted, stopped_on_conflicts,
};
pub use pty::{Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};
pub use pull_request::{Checks, Label, PullRequest, PullRequests, Review, Verdict};
pub use recent::{RecentBackend, RecentProject};
pub use review::{DiffLine, ReviewComment, ReviewPlace, ReviewThread};
pub use runs::{Run, RunStatus, Runs};
pub use saved_review::{ReviewBackend, SavedComment, SavedFile, SavedPlace, SavedReview, Texts};
pub use terminal::{Terminal, TerminalStatus};
pub use terminals::{Closing, Terminals};
pub use text::Rope;
pub use toml_file::TomlFile;
pub use unmerged::{Loss, Unmerged};
/// The terminal emulator a [`Terminal`]'s screen comes from.
pub use vt100;
pub use worktree_files::WorktreeFiles;

/// Installs the few grammars this crate's tests use, rather than linking every bundled one.
#[cfg(test)]
pub(crate) fn install_test_grammars() {
    #[cfg(not(target_arch = "wasm32"))]
    language::install_grammars(language::grammar_lookup! {
        "javascript" => arborium_javascript,
        "json" => arborium_json,
        "rust" => arborium_rust,
        "typescript" => arborium_typescript,
    });
}
