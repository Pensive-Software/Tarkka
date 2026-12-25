//! Merges a branch in, and reads or aborts a merge left to finish.

use std::fs;

use anyhow::Result;
use model::{InProgress, Merged, Merging, short_sha};

use crate::{command::Runner, conflicts, rebase};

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

/// What Git stopped partway through in the worktree, if anything.
pub(crate) fn in_progress(cli: &Runner<'_>) -> Option<InProgress> {
    let merging = merging(cli).map(InProgress::Merge);
    merging.or_else(|| rebase::rebasing(cli).map(InProgress::Rebase))
}

/// The merge left to finish in the worktree, if any, named as Git's message for it names it, with
/// the files it stopped on.
fn merging(cli: &Runner<'_>) -> Option<Merging> {
    let head = text(
        &cli.git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"])
            .ok()?,
    );
    let path = text(&cli.git(&["rev-parse", "--git-path", "MERGE_MSG"]).ok()?);
    let message = message(&fs::read_to_string(cli.dir().join(path)).unwrap_or_default());
    let from = message.lines().next().and_then(merged_from);
    let from = from.map_or_else(|| short_sha(&head).to_owned(), str::to_owned);
    Some(Merging {
        from: from.into(),
        message: message.into(),
        conflicted: conflicts::files(cli).unwrap_or_default(),
    })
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
