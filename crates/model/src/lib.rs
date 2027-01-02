//! Application state, and the traits that I/O backends implement for it.

mod backend;
mod binary_conflict;
mod blame;
mod changes;
mod claims;
mod clock;
mod config;
mod conflict;
mod countdown;
mod desktop;
mod diff;
mod document;
mod emulator;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod forge;
mod generation;
mod git;
mod git_problem;
mod history;
mod language_server;
mod live_pull_request;
mod load;
mod merge_queue;
mod merging;
mod notice;
mod notices;
mod package_file;
mod progress;
mod project_file;
mod projects;
mod pty;
mod pull_request;
mod pull_request_list;
mod queue;
mod recent;
mod review;
mod runs;
mod save;
mod svg;
mod terminal;
mod terminals;
mod toml_file;
mod unmerged;
mod updates;
mod worktree_files;

pub use backend::{Backend, Failure};
pub use binary_conflict::BinaryConflict;
pub use blame::{Blame, Blamed, LineCommit};
pub use changes::{
    Base, Changes, Commit, FileChange, FileKey, FileStatus, InProgress, Joining, LeftBy, Merging,
    Picked, Rebasing, Replayed, Settling, Source, Staging, Stash, Stopped, Upstream, git_order,
    list_order, short_sha,
};
pub use claims::{Claim, Claims};
pub use config::{ConfigBackend, ConfigEvent, ConfigFiles};
pub use conflict::{Conflict, ConflictSide, conflicts, stray_markers, taking};
pub use countdown::Countdown;
pub use desktop::{Desktop, FileManager};
pub use diff::{
    ChangedLines, FileOrigin, FileSource, FileVersions, LineDiff, Version, changed_words,
};
pub use document::{
    Document, DocumentEvent, DocumentSide, DocumentSnapshot, LinesStamp, SyntaxViewport,
};
pub use emulator::Emulator;
pub use forge::{
    ForgeBackend, ForgeCli, ForgeProblem, ForgeRepository, ForgeSignIn, LARGEST_IMAGE, NewComment,
    NewReview, TokenSource, WriteProblem,
};
pub(crate) use generation::Ticket;
pub use git::{
    ChangedFile, CheckedOut, Checkout, CommitChanges, Comparison, ConflictSides, Earlier,
    GitBackend, Identity, Merged, Popped, Prompts, PullRequestCommits, Reconcile, Repository,
    Restore, Restored, Reverted, remote_key,
};
pub use git_problem::{GitProblem, GitVersion, Platform};
pub use history::History;
pub use language::{Comment, LanguageHint, TokenRole, TokenSpan, highlight};
pub use language_server::{
    DefinedIn, Definition, Diagnostic, DiagnosticSeverity, FileEvent, FoldersOff, FoundFolder,
    Hover, InlayHint, InlayHintKind, ItemAction, ItemIcon, ItemTone, ItemsReceiver, ItemsSender,
    LanguageGroup, LanguageServerBackend, LanguageSession, OptionKind, OptionValue, PluginChoices,
    PluginFolder, PluginPermission, PluginSource, PluginSummary, ProgressSender, ProgressUpdate,
    Reply, ServerItem, ServerOption, ServerOptions, ServerProgress, ServerProvider, SessionFile,
    SetupProgress, Stamped, Started, Starting, SuppliedFile, Trusted, Workspace, items_channel,
};
pub use live_pull_request::{
    Asked, Changing, DraftReply, DraftReview, EarlierTextArrived, KnownPullRequest,
    LivePullRequest, MergeTaken, NotSaved, OpenPage, PendingComment, PendingId, ReviewSent,
    SAVE_AGAIN_AFTER,
};
pub use load::{Load, ReadError};
pub use merge_queue::{DropReason, Dropped, MergeQueue, QueuePlace};
pub use merging::{
    Block, Merge, MergeMethod, MergePlan, Mergeable, MergedBy, UnderBlock, merging_before,
};
pub use notice::{Detail, Fix, FixStep, FixtureGap, Notice, Origin, Severity};
pub use notices::{Held, Notices};
pub use package_file::{PACKAGE_FILE, PackageFile, PackageManager};
pub use project_file::{PROJECT_FILE, ProjectFile, Rename, RunConfig, RunKind};
pub use projects::{
    Amended, Branch, CommentedCode, CommentsOn, CommitRead, ConflictDocuments, ConflictedFile,
    Discarded, Finished, GitWork, Head, Opened, Opening, Operation, PROJECT_THEMES, Project,
    ProjectId, Projects, ProjectsEvent, RemoteBranch, ServerChoices, ServerItems, ServerWork,
    Tracking, Trust, TrustedRepositories, UNDO_FOR, UnsavedWorktree, UnsentComment, UnsentPage,
    UnsentSummary, Work, WorkKind, Worktree, WorktreeState, skipped_conflicted,
};
pub use pty::{Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};
pub use pull_request::{
    ChangedPaths, Check, CheckState, Checks, CommitOnForge, ForgeId, Label, NewCommits, NextPart,
    PullRequest, PullRequestPart, PullRequestState, PullRequestSummary, PullRequests, Review,
    StateChange, Verdict,
};
pub use pull_request_list::{PullRequestList, PullRequestLists, Unread};
pub use recent::{
    OpenPanel, OpenTab, OpenTabs, PageOf, RecentBackend, RecentProject, TabRow, TabSplit, Unpicked,
    WorktreeTabs,
};
pub use review::{
    CommentOnForge, DiffLine, Remark, ReviewComment, ReviewPlace, ReviewThread, ThreadOnForge,
};
pub use runs::{Run, RunFailed, RunStatus, Runs};
pub use svg::{DrawnSvg, SvgDrawer};
pub use terminal::{Terminal, TerminalStatus};
pub use terminals::{Closing, Terminals};
pub use text::{Rope, TextChange};
pub use toml_file::TomlFile;
pub use unmerged::{Loss, Unmerged};
pub use updates::{Release, Update, UpdateBackend, UpdateStatus, Updates};
/// The terminal emulator a [`Terminal`]'s screen comes from.
pub use vt100;
pub use worktree_files::{FolderContents, OpenedFolders, WorktreeFiles};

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
