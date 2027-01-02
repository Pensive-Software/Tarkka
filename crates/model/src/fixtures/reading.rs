//! Changed files to read from top to bottom: a pull request of everyday size and a sweeping one,
//! with invented code.

mod blocks;
mod threads;

use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use gpui::{App, AppContext, Entity};

use self::blocks::{BLOCKS, Block, GUIDE, HEAD, MANIFEST};
pub(super) use self::threads::on_forge;
use self::threads::on_whole_file;
pub use self::threads::{everyday_threads, sweeping_threads};
use super::{
    FakeForge, FakeGit, as_of,
    fake_git::Tree,
    pull_requests::{ME, everyday_pull, unsaid},
};
use crate::{
    Backend, Document, FileChange, FileKey, FileOrigin, FileSource, FileStatus, FileVersions,
    ForgeBackend, ForgeId, ForgeRepository, GitBackend, LivePullRequest, Origin, PullRequest,
    PullRequestCommits, PullRequestLists, PullRequestSummary, PullRequests, Remark, Review, Source,
    Verdict, Version, document::Contents,
};

/// A changed file with both of its versions open.
pub struct ChangedFile {
    pub change: FileChange,
    pub document: Entity<Document>,
}

/// How a sample file changes. The numbers count its blocks.
#[derive(Clone, Copy)]
enum Edit {
    Added(usize),
    Deleted(usize),
    /// Every `every`th of `blocks` edited, starting with the `first`.
    Edited {
        blocks: usize,
        first: usize,
        every: usize,
    },
    /// A new run of blocks after the first `after` of `blocks`.
    Grown {
        blocks: usize,
        after: usize,
        by: usize,
    },
    /// Moved here from another file, with nothing edited.
    Moved(&'static str),
    Manifest,
    Guide,
}

const FEW: Edit = Edit::Edited {
    blocks: 9,
    first: 1,
    every: 9,
};

const DESCRIPTION: &str = "\
A boat now waits when a train that feeds it is **late**, up to a limit the harbor office sets. \
Follows up on #402.

### What changes

- `Keeper` decides which boats wait, and for how long
- The screens on the pier say so, in words and as a time
- A hold ends when the boat leaves

Tried with last week's timetable. Closes #398.
";

/// 18 files, two of them long, where boats learn to wait for late trains.
pub fn everyday(cx: &mut App) -> Vec<ChangedFile> {
    let edits = everyday_edits().into_iter();
    edits
        .map(|(path, edit)| changed_file(path.to_string(), edit, cx))
        .collect()
}

/// A file, and its text, that [`FakeLanguageServers`](super::FakeLanguageServers) finds an error
/// and a warning in, with a function that it says something about.
pub const UNFINISHED: (&str, &str) = (
    "crates/ferry/src/holds/announce.rs",
    r#"use crate::{holds::Hold, screens::Platform};

/// What the screens say while a boat waits for a late train.
fn waiting(boat: &str) -> String {
    format!("The {boat} is waiting for your train")
}

/// Tells everyone on the platform that their boat waits.
pub fn tell_platform(hold: &Hold, platform: &mut Platform) {
    let said = waiting(&hold.boat);
    platform.show(&said);
    log::info!("told platform {}", platform.nme);
}

/// The harbor office has no screen yet.
pub fn tell_office(hold: &Hold) {
    todo!("call them about {}", hold.boat)
}
"#,
);

/// A file, and its text, that the pull request with [`UNFINISHED`] in it uses and doesn't change.
pub const UNCHANGED: (&str, &str) = (
    "crates/ferry/src/screens.rs",
    "/// The screen on a platform.\npub struct Platform {\n    pub name: String,\n}\n",
);

/// A pull request that changes what [`everyday`] does, with its threads, and the repository it's
/// open in, whose remote in `git` has it.
pub fn everyday_pull_request(git: &FakeGit, cx: &mut App) -> (PullRequest, ForgeRepository) {
    let mut full = unsaid(PullRequestSummary {
        head: "late-trains".into(),
        ..everyday_pull()
    });
    full.pull.files = everyday_edits().len();
    full.pull.paths = everyday_edits()
        .into_iter()
        .map(|(path, _)| PathBuf::from(path))
        .collect();
    full.description = DESCRIPTION.into();
    full.pull.wants_you = true;
    full.waiting_on = vec!["vera".into()];
    let review = |by: &str, verdict| Review {
        by: by.to_string().into(),
        verdict,
        at: full.pull.updated,
    };
    full.pull.reviews = vec![
        review("jonas", Verdict::ChangesRequested),
        review("mira", Verdict::Commented),
    ];
    full.threads = everyday_threads(&everyday(cx), cx);
    full.threads.push(on_whole_file());
    full.remarks = everyday_remarks();
    let repository = ForgeRepository {
        remote: "github.com/ferry/ferry".into(),
        path: "ferry/ferry".into(),
        issues: "https://github.com/ferry/ferry/issues/".into(),
    };
    let (base, head) = everyday_trees();
    git.offer(PullRequestCommits::new(&repository, &full.pull), base, head);
    (full, repository)
}

/// The pull request of [`everyday_pull_request`], `with` something about it changed, on a forge
/// that keeps what's written on it.
pub fn everyday_on_forge(
    git: &FakeGit,
    with: impl FnOnce(&mut PullRequest),
    cx: &mut App,
) -> (PullRequestSummary, Arc<FakeForge>, Entity<LivePullRequest>) {
    let (mut full, repository) = everyday_pull_request(git, cx);
    with(&mut full);
    serve(full, repository, cx)
}

/// The same pull request with [`UNFINISHED`] in it too.
pub fn unfinished_on_forge(
    git: &FakeGit,
    cx: &mut App,
) -> (PullRequestSummary, Arc<FakeForge>, Entity<LivePullRequest>) {
    let (mut full, repository) = everyday_pull_request(git, cx);
    let (mut base, mut head) = everyday_trees();
    let (unchanged, text) = UNCHANGED;
    for tree in [&mut base, &mut head] {
        tree.insert(unchanged.into(), Version::Text(text.into()));
    }
    let (path, text) = UNFINISHED;
    head.insert(path.into(), Version::Text(text.into()));
    full.pull.head_commit = "d".repeat(40);
    full.pull.files += 1;
    let paths = everyday_edits().into_iter().map(|(path, _)| path);
    full.pull.paths = paths.chain([path]).map(PathBuf::from).collect();
    git.offer(PullRequestCommits::new(&repository, &full.pull), base, head);
    serve(full, repository, cx)
}

fn serve(
    full: PullRequest,
    repository: ForgeRepository,
    cx: &mut App,
) -> (PullRequestSummary, Arc<FakeForge>, Entity<LivePullRequest>) {
    let pull = full.pull.clone();
    let forge = Arc::new(FakeForge::of(full));
    let lists = cx.new(|_| PullRequestLists::new(Some(forge.clone())));
    let on_forge = lists.update(cx, |lists, cx| lists.open(repository, pull.clone(), cx));
    PullRequestLists::set_global(lists, cx);
    let on_forge = on_forge.expect("it has a forge");
    (pull, forge, on_forge)
}

/// Pushes a commit that adds a line at the top of the manifest, which moves the comments there one
/// line down. `pull` is from [`everyday_on_forge`]. Returns the pull request with the new commit.
pub fn push_everyday(
    git: &FakeGit,
    forge: &FakeForge,
    repository: &ForgeRepository,
    pull: &PullRequestSummary,
) -> PullRequestSummary {
    let mut manifest = None;
    let pushed = push(git, forge, repository, pull, |_, head| {
        for (path, version) in head {
            if let Version::Text(text) = version
                && path.ends_with("Cargo.toml")
            {
                text.insert_str(0, "# Boats and trains\n");
                manifest = Some(path.clone());
            }
        }
    });
    forge.move_down(&manifest.expect("it changes the manifest"));
    pushed
}

/// Pushes a commit with any change. `edit` gets the files as they were before the pull request and
/// as they are after it, and changes the second. Otherwise the same as [`push_everyday`].
pub fn push(
    git: &FakeGit,
    forge: &FakeForge,
    repository: &ForgeRepository,
    pull: &PullRequestSummary,
    edit: impl FnOnce(&Tree, &mut Tree),
) -> PullRequestSummary {
    let mut pushed = pull.clone();
    let again = pull.head_commit.starts_with('f');
    pushed.head_commit = if again { "e" } else { "f" }.repeat(40);
    let (base, mut head) = everyday_trees();
    edit(&base, &mut head);
    git.offer(PullRequestCommits::new(repository, &pushed), base, head);
    forge.serve(PullRequests {
        me: ME.into(),
        open: vec![pushed.clone()],
        unread: HashSet::new(),
    });
    // GitHub refuses comments on older commits as soon as someone pushes. The fake only does so
    // after the pull request has been read again, so this reads it.
    (forge.pull_request(repository, pushed.number)).expect("it's served");
    pushed
}

/// The files [`everyday`] changes, before and after.
pub(super) fn everyday_trees() -> (Tree, Tree) {
    let (mut base, mut head) = (Tree::new(), Tree::new());
    for (path, edit) in everyday_edits() {
        let (old, new) = versions(path, edit);
        let old_path = match edit {
            Edit::Moved(from) => from,
            _ => path,
        };
        base.insert(PathBuf::from(old_path), old);
        head.insert(PathBuf::from(path), new);
    }
    for tree in [&mut base, &mut head] {
        tree.retain(|_, version| *version != Version::Missing);
    }
    (base, head)
}

/// `minutes` old, and a bot's when its author is called one.
pub fn remark(author: &str, verdict: Option<Verdict>, minutes: u64, text: &str) -> Remark {
    Remark {
        id: ForgeId(format!("remark-{author}-{minutes}")),
        author: author.into(),
        by_bot: author.ends_with("-bot"),
        text: text.into(),
        at: as_of() - Duration::from_secs(minutes * 60),
        verdict,
    }
}

fn everyday_remarks() -> Vec<Remark> {
    vec![
        remark(
            "coverage-bot",
            None,
            300,
            "Coverage went from 81.2% to 82.0%, with 4 files changed.",
        ),
        remark(
            "mira",
            None,
            245,
            "Tried it with last Tuesday's timetable and the 09:12 held the right boat. Does the \
             harbor office get told as well?",
        ),
        remark(
            "ragna",
            None,
            240,
            "Only through the screens for now. Telling the office is #421.",
        ),
        remark(
            "jonas",
            Some(Verdict::ChangesRequested),
            120,
            "The timing is right. I'd like the three fields read in one go before this goes in, \
             the rest is small.",
        ),
        remark(
            "mira",
            Some(Verdict::Commented),
            60,
            "The words on the screens are clear. A few small things are on the lines.",
        ),
    ]
}

fn everyday_edits() -> [(&'static str, Edit); 18] {
    let half = Edit::Edited {
        blocks: 16,
        first: 0,
        every: 2,
    };
    let two = Edit::Edited {
        blocks: 22,
        first: 5,
        every: 13,
    };
    [
        ("Cargo.toml", Edit::Manifest),
        ("docs/holds.md", Edit::Guide),
        ("crates/ferry/src/board/departure_row.rs", FEW),
        ("crates/ferry/src/events/arrival.rs", FEW),
        ("crates/ferry/src/events/hold_event.rs", Edit::Added(2)),
        ("crates/ferry/src/holds/hold.rs", Edit::Added(16)),
        ("crates/ferry/src/holds/hold_reason.rs", Edit::Added(3)),
        ("crates/ferry/src/holds/keeper.rs", Edit::Added(12)),
        ("crates/ferry/src/notices/banner.rs", two),
        ("crates/ferry/src/notices/late_train.rs", Edit::Deleted(6)),
        ("crates/ferry/src/sailing/crossing.rs", two),
        ("crates/ferry/src/sailing/plan.rs", FEW),
        (
            "crates/ferry/src/sailing/timetable.rs",
            Edit::Grown {
                blocks: 14,
                after: 6,
                by: 9,
            },
        ),
        ("crates/ferry/src/trains/connection.rs", half),
        (
            "crates/ferry/src/trains/feed.rs",
            Edit::Moved("crates/ferry/src/trains/live_feed.rs"),
        ),
        ("crates/ferry/src/util/clock.rs", FEW),
        ("crates/ferry/src/util/collections.rs", FEW),
        ("crates/ferry/tests/holds.rs", Edit::Added(9)),
    ]
}

/// 657 files, most of them changed in a line or two, a few in hundreds.
pub fn sweeping(cx: &mut App) -> Vec<ChangedFile> {
    const FOLDERS: &[&str] = &[
        "board",
        "board/screens",
        "board/sounds",
        "config",
        "config/display",
        "config/piers/north/signs",
        "crew",
        "crew/rota",
        "data",
        "data/harbors",
        "data/import",
        "data/import/legacy",
        "events",
        "events/boarding",
        "events/crew",
        "events/trains",
        "events/weather",
        "holds",
        "holds/rules",
        "notices",
        "notices/banner",
        "sailing",
        "sailing/crossing",
        "sailing/plan",
        "sailing/plan/tides",
        "tickets",
        "tickets/fares",
        "tickets/refunds",
        "trains",
        "trains/feeds",
        "util",
        "util/text",
    ];
    const FIRST: &[&str] = &[
        "berth", "buoy", "cabin", "deck", "gangway", "harbor", "mooring", "pilot", "ramp", "tide",
    ];
    const LAST: &[&str] = &["alert", "card", "index", "list", "panel", "record", "state"];
    let mut files = vec![
        changed_file("Cargo.toml".into(), Edit::Manifest, cx),
        changed_file("docs/holds.md".into(), Edit::Guide, cx),
    ];
    // Spread over the folders unevenly but the same way on every run.
    let mut paths = Vec::new();
    for (place, folder) in FOLDERS.iter().enumerate() {
        for (index, first) in FIRST.iter().enumerate() {
            for (nth, last) in LAST.iter().enumerate() {
                let spread = place * 31 + index * 17 + nth * 7;
                if spread % 10 < 3 {
                    paths.push(format!("crates/ferry/src/{folder}/{first}_{last}.rs"));
                }
            }
        }
    }
    paths.truncate(600);
    let checks = FIRST.iter().flat_map(|first| {
        LAST.iter()
            .map(move |last| format!("tools/checks/src/{first}/{last}.rs"))
    });
    let rest = 657 - files.len() - paths.len();
    paths.extend(checks.take(rest));
    for (index, path) in paths.into_iter().enumerate() {
        let edit = match index {
            40 => Edit::Added(60),
            200 => Edit::Grown {
                blocks: 30,
                after: 12,
                by: 40,
            },
            _ if index % 29 == 7 => Edit::Deleted(1 + index % 5),
            _ if index % 17 == 3 => Edit::Added(1 + index % 9),
            _ if index % 11 == 5 => Edit::Edited {
                blocks: 24,
                first: index % 8,
                every: 9,
            },
            _ => Edit::Edited {
                blocks: 7,
                first: index % 7,
                every: 7,
            },
        };
        files.push(changed_file(path, edit, cx));
    }
    files
}

/// The file at `path` before and after `edit`.
fn versions(path: &str, edit: Edit) -> (Version, Version) {
    let stem = path.rsplit('/').next().unwrap_or(path);
    let name = stem.split('.').next().unwrap_or(stem);
    // Each file starts at a block of its own, so neighbors don't read the same.
    let shift = path.bytes().map(usize::from).sum::<usize>();
    let block = |index: usize| &BLOCKS[(index + shift) % BLOCKS.len()];
    let text = |blocks: Vec<&'static str>| Version::Text(filled(&blocks.join("\n"), name));
    let old = |block: &Block| block.old;
    let new = |block: &Block| block.new;
    let whole = |count: usize, side: fn(&Block) -> &'static str| {
        text(
            [side(&HEAD)]
                .into_iter()
                .chain((0..count).map(|index| side(block(index))))
                .collect(),
        )
    };
    match edit {
        Edit::Added(count) => (Version::Missing, whole(count, new)),
        Edit::Deleted(count) => (whole(count, old), Version::Missing),
        Edit::Edited {
            blocks,
            first,
            every,
        } => {
            let edited = (0..blocks).map(|index| {
                if index % every == first {
                    block(index).new
                } else {
                    block(index).old
                }
            });
            let edited = [HEAD.old].into_iter().chain(edited).collect();
            (whole(blocks, old), text(edited))
        }
        Edit::Grown { blocks, after, by } => {
            let kept = |index: usize| block(index).old;
            let grown = (0..after)
                .map(kept)
                .chain((0..by).map(|index| block(index + after).new))
                .chain((after..blocks).map(kept));
            let grown = [HEAD.new].into_iter().chain(grown).collect();
            (whole(blocks, old), text(grown))
        }
        Edit::Moved(_) => (whole(8, old), whole(8, old)),
        Edit::Manifest => (text(vec![MANIFEST.old]), text(vec![MANIFEST.new])),
        Edit::Guide => (Version::Missing, text(vec![GUIDE])),
    }
}

/// `text` about `name`, a file's name in snake case.
fn filled(text: &str, name: &str) -> String {
    let pascal: String = name
        .split('_')
        .map(|word| {
            let (first, rest) = word.split_at(word.len().min(1));
            first.to_uppercase() + rest
        })
        .collect();
    text.replace("~name~", name).replace("~Name~", &pascal)
}

/// A file at `path` whose uncommitted text is `new`, where the last commit has `old`. It can be
/// edited.
pub fn uncommitted_file(path: &str, old: &str, new: &str, cx: &mut App) -> ChangedFile {
    let source = |origin| FileSource {
        path: path.into(),
        origin,
    };
    let versions = FileVersions {
        old_source: source(FileOrigin::Commit(Some("3f1c9d2".into()))),
        new_source: source(FileOrigin::Worktree),
        old: Version::Text(old.into()),
        new: Version::Text(new.into()),
    };
    let change = FileChange {
        worktree: Some(FileStatus::Modified),
        ..FileChange::at(path.into())
    };
    opened(change, Source::Uncommitted, versions, cx)
}

fn changed_file(path: String, edit: Edit, cx: &mut App) -> ChangedFile {
    let (old, new) = versions(&path, edit);
    let renamed_from = match edit {
        Edit::Moved(from) => Some(PathBuf::from(from)),
        _ => None,
    };
    let status = match edit {
        Edit::Added(_) | Edit::Guide => FileStatus::Added,
        Edit::Deleted(_) => FileStatus::Deleted,
        Edit::Moved(_) => FileStatus::Renamed,
        Edit::Edited { .. } | Edit::Grown { .. } | Edit::Manifest => FileStatus::Modified,
    };
    let path = PathBuf::from(path);
    let source = |path: &PathBuf, commit: &str| FileSource {
        path: path.clone(),
        origin: FileOrigin::Commit(Some(commit.to_string())),
    };
    let versions = FileVersions {
        old_source: source(renamed_from.as_ref().unwrap_or(&path), "3f1c9d2"),
        new_source: source(&path, "a81be07"),
        old,
        new,
    };
    let change = FileChange {
        renamed_from,
        index: Some(status),
        ..FileChange::at(path)
    };
    opened(change, Source::Commit("a81be07".into()), versions, cx)
}

/// `change` in `source`, with its lines counted and its `versions` open.
fn opened(
    mut change: FileChange,
    source: Source,
    versions: FileVersions,
    cx: &mut App,
) -> ChangedFile {
    let contents = Contents::new(versions).expect("the samples are text");
    let key = FileKey {
        source,
        path: change.path.clone(),
    };
    let git: Arc<dyn GitBackend> = Arc::new(FakeGit::default());
    let git = Backend::new(git, Origin::Fixture);
    let document = Document::new(
        "~/Projects/ferry".into(),
        key,
        contents,
        Arc::default(),
        git,
    );
    for lines in &document.diff().changes {
        change.added += lines.new.len();
        change.removed += lines.old.len();
    }
    ChangedFile {
        change,
        document: cx.new(|_| document),
    }
}
