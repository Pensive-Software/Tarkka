//! Application state, and the traits that I/O backends implement for it.

mod backend;
mod changes;
mod claims;
mod clock;
mod config;
mod conflict;
mod desktop;
mod diff;
mod document;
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
mod queue;
mod recent;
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
pub use desktop::Desktop;
pub use diff::{
    ChangedLines, FileOrigin, FileSource, FileVersions, LineDiff, Version, changed_words,
};
pub use document::{
    Document, DocumentEvent, DocumentSide, DocumentSnapshot, LinesStamp, SyntaxViewport,
};
pub(crate) use generation::Ticket;
pub use git::{
    Checkout, ConflictSides, GitBackend, Identity, Merged, Prompts, Reconcile, Repository, Restore,
    Restored, remote_key,
};
pub use git_problem::{GitProblem, GitVersion, Platform};
pub use language::{Comment, TokenRole, TokenSpan};
pub use language_server::{
    Definition, Diagnostic, DiagnosticSeverity, FileEvent, Hover, InlayHint, InlayHintKind,
    LanguageGroup, LanguageServerBackend, LanguageSession, Reply, ServerOption, ServerOptions,
    ServerProvider, SessionFile, Stamped, Started, Starting,
};
pub use load::Load;
pub use notice::{FixtureGap, Notice, Origin, Severity};
pub use notices::{Held, Notices};
pub use project_file::{PROJECT_FILE, ProjectFile, RunConfig};
pub use projects::{
    Amended, Branch, Discarded, Finished, GitWork, Opened, Operation, PROJECT_THEMES, Project,
    ProjectId, Projects, ProjectsEvent, RemoteBranch, ServerChoices, Tracking, Trust,
    TrustedRepositories, UNDO_FOR, Work, WorkKind, Worktree, stash_conflicted,
    stopped_on_conflicts,
};
pub use recent::{RecentBackend, RecentProject};
pub use text::Rope;
pub use toml_file::TomlFile;
pub use unmerged::{Loss, Unmerged};
pub use worktree_files::WorktreeFiles;

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn install_test_grammars() {
    use std::sync::OnceLock;

    use language::CompiledGrammar;

    fn lookup(language: &str) -> Option<&'static CompiledGrammar> {
        match language {
            "javascript" => {
                static GRAMMAR: OnceLock<Option<CompiledGrammar>> = OnceLock::new();
                GRAMMAR
                    .get_or_init(|| {
                        CompiledGrammar::new(
                            "javascript",
                            arborium_javascript::language(),
                            arborium_javascript::HIGHLIGHTS_QUERY,
                        )
                    })
                    .as_ref()
            }
            "json" => {
                static GRAMMAR: OnceLock<Option<CompiledGrammar>> = OnceLock::new();
                GRAMMAR
                    .get_or_init(|| {
                        CompiledGrammar::new(
                            "json",
                            arborium_json::language(),
                            arborium_json::HIGHLIGHTS_QUERY,
                        )
                    })
                    .as_ref()
            }
            "rust" => {
                static GRAMMAR: OnceLock<Option<CompiledGrammar>> = OnceLock::new();
                GRAMMAR
                    .get_or_init(|| {
                        CompiledGrammar::new(
                            "rust",
                            arborium_rust::language(),
                            arborium_rust::HIGHLIGHTS_QUERY,
                        )
                    })
                    .as_ref()
            }
            "typescript" => {
                static GRAMMAR: OnceLock<Option<CompiledGrammar>> = OnceLock::new();
                GRAMMAR
                    .get_or_init(|| {
                        CompiledGrammar::new(
                            "typescript",
                            arborium_typescript::language(),
                            &arborium_typescript::HIGHLIGHTS_QUERY,
                        )
                    })
                    .as_ref()
            }
            _ => None,
        }
    }

    language::install_grammars(lookup);
}
