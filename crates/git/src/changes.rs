//! A worktree's uncommitted files, its branch's commits and the repository's stashes.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::Result;
use model::{
    Base, Changes, Commit, CommitChanges, Earlier, FileChange, FileStatus, Upstream, Version,
};

use crate::{
    command::Runner,
    merge,
    parse::{self, LoggedCommit},
    stash,
};

/// The most commits listed from the branch, or from the base where the branch started, so a
/// long-lived branch still reads quickly.
const MAX_COMMITS: usize = 100;
/// How many more commits are read than are listed, since Git counts them before [`parse::log`] puts
/// them in order. A list that's cut off can still show a commit above ones built on it when a clock was
/// wrong or more commits than this share a second.
const SPARE_COMMITS: usize = 50;
/// An untracked file larger than this counts no lines, rather than being read to count them.
const MAX_COUNTED_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn changes(
    cli: &Runner<'_>,
    earlier: Earlier,
    named_base: Option<&str>,
) -> Result<Changes> {
    let head = text(cli.git(&["rev-parse", "-q", "--verify", "HEAD"]).ok());
    let branch = text(cli.git(&["symbolic-ref", "-q", "--short", "HEAD"]).ok());
    let mut uncommitted = uncommitted(cli, head.is_some())?;
    let Some(head) = head else {
        // Before the first commit there's nothing to compare with.
        return Ok(Changes {
            uncommitted,
            ..Changes::default()
        });
    };
    let tracking = match &branch {
        Some(branch) => tracking(cli, branch)?,
        None => None,
    };
    let remote = tracking
        .as_ref()
        .map_or("origin", |tracking| tracking.remote.as_str());
    let named = named_base.and_then(|name| base_refs(cli, remote, name));
    let unknown_base = named_base.filter(|_| named.is_none()).map(Into::into);
    let was_named = named.is_some();
    let base = named
        .or_else(|| guessed_base(cli, remote))
        .filter(|(name, _)| branch.as_deref() != Some(name.as_str()));
    let unpushed: Option<HashSet<String>> = match &tracking {
        Some(tracking) => {
            let exclude = format!("^{}", tracking.reference);
            let listed = cli.git(&["rev-list", &head, &exclude, "--"])?;
            Some(lines(&listed).collect())
        }
        None => None,
    };
    let excluded = base.iter().flat_map(|(_, references)| references);
    let mut commits = log(
        cli,
        // One more, to tell whether there are more.
        Earlier::up_to(MAX_COMMITS + 1),
        &std::iter::once(head.clone())
            .chain(excluded.map(|reference| format!("^{reference}")))
            .collect::<Vec<_>>(),
        |sha| {
            unpushed
                .as_ref()
                .is_some_and(|unpushed| !unpushed.contains(sha))
        },
    )?;
    let cut_off = commits.len() > MAX_COMMITS;
    commits.truncate(MAX_COMMITS);
    let earlier = match &base {
        Some((_, references)) if earlier.count > 0 && !cut_off => {
            let mut merge_base = vec!["merge-base", head.as_str()];
            merge_base.extend(references.iter().map(String::as_str));
            // Unrelated histories have no commit in common, and so nothing earlier.
            match text(cli.git(&merge_base).ok()) {
                Some(start) => {
                    let count = earlier.count.min(MAX_COMMITS);
                    log(cli, Earlier { count, ..earlier }, &[start], |_| true)?
                }
                None => Vec::new(),
            }
        }
        _ => Vec::new(),
    };
    let in_progress = merge::in_progress(cli);
    if let Some(in_progress) = &in_progress {
        // Branches with no commit in common have none to compare with, and nor does a branch's very
        // first commit, so none of it is marked.
        let brought_in = merge::brought_in(cli, in_progress).unwrap_or_default();
        for file in &mut uncommitted {
            let brought_in = brought_in.contains(&file.path);
            file.merged_in = in_progress.joining().filter(|_| brought_in);
            // Git leaves a submodule's folder at its old commit, which staging it would put back.
            // Until the user moves it to another, it has no lines that differ from HEAD.
            let unmoved = file.index == Some(FileStatus::Deleted)
                || file.index.is_some() && (file.added, file.removed) == (0, 0);
            let at = cli.dir().join(&file.path);
            if brought_in && unmoved && at.symlink_metadata().is_ok_and(|it| it.is_dir()) {
                file.worktree = None;
            }
        }
    }
    Ok(Changes {
        base: base.map(|(branch, _)| Base {
            branch: branch.into(),
            named: was_named,
        }),
        upstream: tracking.map(|tracking| Upstream {
            remote: tracking.remote.into(),
            behind: tracking.behind,
        }),
        unknown_base,
        head: Some(head.into()),
        uncommitted,
        commits,
        cut_off,
        earlier,
        in_progress,
        stashes: stash::list(cli)?,
    })
}

/// The newest `wanted` of the commits `picked` names, with `pushed` telling which the upstream has.
fn log(
    cli: &Runner<'_>,
    wanted: Earlier,
    picked: &[String],
    pushed: impl Fn(&str) -> bool,
) -> Result<Vec<Commit>> {
    let mut asked = wanted.count + SPARE_COMMITS;
    // Git can't leave out the merges, or a commit could be listed above one built on it through a
    // merge.
    let listed = loop {
        let mut listed = parse::log(&cli.git(&parse::log_args(Some(asked), picked))?);
        let whole = listed.len() < asked;
        listed.retain(|commit| wanted.merges || !commit.is_merge());
        if whole || listed.len() >= wanted.count {
            break listed;
        }
        asked *= 2;
    };
    Ok(listed
        .into_iter()
        .take(wanted.count)
        .map(|logged| {
            let pushed = pushed(&logged.sha);
            listed_commit(logged, pushed)
        })
        .collect())
}

fn listed_commit(logged: LoggedCommit, pushed: bool) -> Commit {
    Commit {
        pushed,
        merge: logged.is_merge(),
        sha: logged.sha.into(),
        author: logged.author.into(),
        title: logged.title.into(),
        description: logged.description.map(Into::into),
    }
}

pub(crate) fn history(cli: &Runner<'_>) -> Result<Vec<Commit>> {
    let logged = parse::log(&cli.git(&parse::log_args(None, &["HEAD".into()]))?);
    let commits = logged.into_iter().map(|it| listed_commit(it, true));
    Ok(commits.collect())
}

pub(crate) fn commit_changes(cli: &Runner<'_>, sha: &str) -> Result<CommitChanges> {
    Ok(parse::commit(&cli.git(&parse::commit_args(sha))?))
}

pub(crate) fn changed_paths(cli: &Runner<'_>, commits: &[&str]) -> Result<HashSet<PathBuf>> {
    if commits.is_empty() {
        return Ok(HashSet::new());
    }
    let listed = cli.git(&parse::changed_paths_args(commits))?;
    Ok(parse::changed_paths(&listed))
}

fn uncommitted(cli: &Runner<'_>, has_head: bool) -> Result<Vec<FileChange>> {
    let submodules = cli.submodule_args();
    let mut files = parse::uncommitted(&cli.git(&[parse::UNCOMMITTED, submodules].concat())?);
    // `git diff` against HEAD refreshes the index, writing it even in a restricted repository and
    // taking the lock the user's own Git needs, so it's `diff-index`, which only reads it. Before
    // the first commit only staged files can be compared, with nothing, and `diff --cached` never
    // looks at the worktree.
    let (command, against) = match has_head {
        true => ("diff-index", "HEAD"),
        false => ("diff", "--cached"),
    };
    let args = [&[command], parse::LINE_COUNTS, submodules, &[against, "--"]].concat();
    let counts = parse::line_counts(&cli.git(&args)?);
    for file in &mut files {
        (file.added, file.removed) = match counts.get(&file.path) {
            Some(&count)
                if file.index.is_some() || file.worktree != Some(FileStatus::Untracked) =>
            {
                count
            }
            _ => (untracked_lines(&cli.dir().join(&file.path)), 0),
        };
    }
    Ok(files)
}

/// The lines in a file Git doesn't track yet, all of them added.
fn untracked_lines(path: &Path) -> usize {
    let small = fs::metadata(path).is_ok_and(|metadata| metadata.len() <= MAX_COUNTED_BYTES);
    match small
        .then(|| fs::read(path).ok())
        .flatten()
        .map(Version::from_bytes)
    {
        Some(Version::Text(text)) => text.lines().count(),
        _ => 0,
    }
}

struct Tracking {
    remote: String,
    /// Its full ref, such as `refs/remotes/origin/main`.
    reference: String,
    behind: usize,
}

fn tracking(cli: &Runner<'_>, branch: &str) -> Result<Option<Tracking>> {
    let local = format!("refs/heads/{branch}");
    let listed = cli.git(&[
        "for-each-ref",
        "--format=%(upstream:remotename)%00%(upstream)",
        &local,
    ])?;
    let Some((remote, reference)) = lines(&listed)
        .next()
        .and_then(|line| {
            line.split_once('\0')
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
        })
        .filter(|(_, reference)| !reference.is_empty())
    else {
        return Ok(None);
    };
    // The upstream is configured but hasn't been fetched yet.
    let Some(reference) = resolve(cli, &reference) else {
        return Ok(None);
    };
    let range = format!("HEAD..{reference}");
    let behind = text(Some(cli.git(&["rev-list", "--count", &range, "--"])?))
        .and_then(|count| count.parse().ok())
        .unwrap_or(0);
    Ok(Some(Tracking {
        remote,
        reference,
        behind,
    }))
}

/// The base branch every branch of the repository is compared with, as [`base_refs`] gives it
/// for a branch that tracks nothing: the one named `named` when the repository has it, or else
/// the guess.
pub(crate) fn repository_base(
    cli: &Runner<'_>,
    named: Option<&str>,
) -> Option<(String, Vec<String>)> {
    named
        .and_then(|name| base_refs(cli, "origin", name))
        .or_else(|| guessed_base(cli, "origin"))
}

/// The branch this one most likely started from, as [`base_refs`] gives it: the remote's default
/// branch, or failing that `main` or `master`.
fn guessed_base(cli: &Runner<'_>, remote: &str) -> Option<(String, Vec<String>)> {
    let remote_head = format!("refs/remotes/{remote}/HEAD");
    let default = text(cli.git(&["symbolic-ref", "-q", &remote_head]).ok()).and_then(|target| {
        Some(
            target
                .strip_prefix(&format!("refs/remotes/{remote}/"))?
                .to_owned(),
        )
    });
    let fallbacks = ["main", "master"].map(String::from);
    let fallbacks = fallbacks
        .into_iter()
        .filter(|name| Some(name) != default.as_ref());
    default
        .clone()
        .into_iter()
        .chain(fallbacks)
        .find_map(|name| base_refs(cli, remote, &name))
}

/// The base branch `name`, as its name and the refs whose commits aren't this branch's, when the
/// repository has it. Its refs on `remote` and on `origin` count, for a fork whose upstream is
/// `origin`, and so does the local one, since any may be behind the others.
fn base_refs(cli: &Runner<'_>, remote: &str, name: &str) -> Option<(String, Vec<String>)> {
    let mut references = vec![format!("refs/remotes/{remote}/{name}")];
    if remote != "origin" {
        references.push(format!("refs/remotes/origin/{name}"));
    }
    references.push(format!("refs/heads/{name}"));
    // A name such as `main:README` resolves too, to a file, so only a commit counts.
    references.retain(|reference| {
        let commit = format!("{reference}^{{commit}}");
        resolve(cli, &commit).is_some()
    });
    (!references.is_empty()).then(|| (name.to_owned(), references))
}

pub(crate) fn resolve(cli: &Runner<'_>, reference: &str) -> Option<String> {
    cli.git(&["rev-parse", "-q", "--verify", reference])
        .is_ok()
        .then(|| reference.to_owned())
}

pub(crate) fn lines(output: &[u8]) -> impl Iterator<Item = String> + '_ {
    output
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| String::from_utf8_lossy(line).into_owned())
}

fn text(output: Option<Vec<u8>>) -> Option<String> {
    lines(&output?).next()
}
