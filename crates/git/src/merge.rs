//! Merges a branch in, and reads or aborts a merge left to finish.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

use anyhow::Result;
use model::{InProgress, LeftBy, Merged, Merging, Settling, short_sha};

use crate::{command::Runner, conflicts, parse, rebase, revert, settling};

/// Merges `branch` into the worktree's branch with Git's message. Stopping on conflicts leaves
/// the merge to finish. Any other failure, such as a hook refusing the commit or a merge already
/// left to finish, is Git's error, even when it leaves the merge to finish too.
pub(crate) fn merge(cli: &Runner<'_>, branch: &str) -> Result<Merged> {
    let conflicted = conflicts::any(cli)?;
    match cli.git(&["merge", "--no-edit", "--quiet", branch]) {
        Ok(_) => Ok(Merged::Done),
        Err(_) if merging(cli).is_some() && conflicts::stopped_on(cli, conflicted)? => {
            Ok(Merged::Conflicted)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn abort(cli: &Runner<'_>) -> Result<()> {
    cli.git(&["merge", "--abort"]).map(drop)
}

pub(crate) fn in_progress(cli: &Runner<'_>) -> Option<InProgress> {
    let merging = merging(cli).map(InProgress::Merge);
    let unfinished = merging.or_else(|| rebase::rebasing(cli).map(InProgress::Rebase));
    unfinished.or_else(|| settling::settling(cli).ok()?.map(InProgress::Settling))
}

fn merging(cli: &Runner<'_>) -> Option<Merging> {
    let joins = text(&cli.git(&["rev-parse", "HEAD", "MERGE_HEAD"]).ok()?);
    let (ours, theirs) = joins.split_once('\n')?;
    let message = prepared_message(cli)?;
    let from = message.lines().next().and_then(merged_from);
    let from = from.map_or_else(|| short_sha(theirs).to_owned(), str::to_owned);
    Some(Merging {
        joins: [ours, theirs].map(|sha| sha.to_owned().into()),
        from: from.into(),
        message: message.into(),
        conflicted: conflicts::files(cli).unwrap_or_default(),
    })
}

/// What Git has ready for the next commit to say, partway through making it.
pub(crate) fn prepared_message(cli: &Runner<'_>) -> Option<String> {
    let wrote = wrote_message(cli)?;
    Some(message(&String::from_utf8(wrote).unwrap_or_default()))
}

/// The file Git writes the message of the next commit to, as it has it there.
pub(crate) fn wrote_message(cli: &Runner<'_>) -> Option<Vec<u8>> {
    let path = text(&cli.git(&["rev-parse", "--git-path", "MERGE_MSG"]).ok()?);
    Some(fs::read(cli.dir().join(path)).unwrap_or_default())
}

/// The files that what's `in_progress` brought in without a conflict, by the paths they have here:
/// what the branch being merged changed since the two split, or the commit a rebase or a cherry-pick
/// stopped on changed, and HEAD hasn't changed the same way.
///
/// `git merge-tree` would say the same, but it writes the merge into the repository each time and
/// runs the merge drivers its config names.
pub(crate) fn brought_in(cli: &Runner<'_>, in_progress: &InProgress) -> Result<HashSet<PathBuf>> {
    let conflicted = in_progress.conflicted();
    let (split, theirs) = match in_progress {
        InProgress::Merge(_) => {
            let split = cli.git(&["merge-base", "HEAD", "MERGE_HEAD"])?;
            (text(&split), "MERGE_HEAD")
        }
        // It stopped to have the commit edited, or was refused it, so what's staged is the user's.
        InProgress::Rebase(_) if conflicted.is_empty() => return Ok(HashSet::new()),
        InProgress::Rebase(_) => ("REBASE_HEAD^".to_owned(), "REBASE_HEAD"),
        InProgress::Settling(Settling {
            left_by: LeftBy::CherryPick(_),
            merged: Some(merged),
            ..
        }) => {
            let mut changed = revert::differing(cli, "HEAD", merged, &[])?;
            changed.retain(|path| !conflicted.contains(path));
            return Ok(changed);
        }
        // Some of Git's merge strategies leave no tree.
        InProgress::Settling(Settling {
            left_by: LeftBy::CherryPick(_),
            ..
        }) => ("CHERRY_PICK_HEAD^".to_owned(), "CHERRY_PICK_HEAD"),
        // It's in no commit, so there's nothing to hold a file for.
        InProgress::Settling(_) => return Ok(HashSet::new()),
    };
    let since = |commit| -> Result<Vec<parse::Difference>> {
        let args = [parse::DIFFERENCES, &[&split, commit, "--"]].concat();
        Ok(parse::differences(&cli.git(&args)?))
    };
    let ours = since("HEAD")?;
    let moved: HashMap<_, _> = (ours.iter())
        .filter_map(|it| Some((it.renamed_from.as_ref()?, &it.path)))
        .collect();
    let ours: HashSet<_> = ours.iter().map(|it| (&it.path, &it.id)).collect();
    let theirs = since(theirs)?;
    let theirs = theirs.iter().map(|it| {
        let path = *moved.get(&it.path).unwrap_or(&&it.path);
        (path, &it.id)
    });
    Ok(theirs
        .filter(|it| !ours.contains(it) && !conflicted.contains(it.0))
        .map(|(path, _)| path.clone())
        .collect())
}

/// The message in a file Git `wrote` it to for a commit left to make, without the comment lines
/// Git adds, such as the ones that list the conflicted files.
pub(crate) fn message(wrote: &str) -> String {
    let message: Vec<&str> = wrote
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    message.join("\n").trim().to_owned()
}

/// What Git's own title for a merge names, such as `origin/main` in "Merge remote-tracking branch
/// 'origin/main'". A title someone wrote names nothing.
fn merged_from(title: &str) -> Option<&str> {
    let kinds = ["branch", "remote-tracking branch", "tag", "commit"];
    let named = kinds.iter().find_map(|kind| {
        let rest = title.strip_prefix("Merge ")?.strip_prefix(kind)?;
        rest.strip_prefix(" '")
    })?;
    named.split_once('\'').map(|(name, _)| name)
}

fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output).trim().to_owned()
}

#[cfg(test)]
mod tests;
