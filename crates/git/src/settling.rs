//! Reads the conflicts left by something other than a merge or a rebase, and ends them, apart from
//! a cherry-pick's, which its commit ends. Git remembers a merge until it's committed, but of a
//! stash it keeps only the conflicted files.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use model::{ConflictSide, LeftBy, Picked, Popped, Settling, short_sha};

use crate::{cherry_pick, command::Runner, conflicts, merge, parse::Conflicting, revert, stash};

/// `None` without conflicts, left or settled, unless Git stopped copying a commit for something
/// else, such as a hook that refused it. Settled ones only count while Git names the commit it's
/// copying, or it's known what else left them and the tree Git merged is there. Git remembers them
/// past the commit, which takes that tree away. A rebase that drops its last commit leaves both
/// behind.
pub(crate) fn settling(cli: &Runner<'_>) -> Result<Option<Settling>> {
    let kept = conflicts::kept(cli)?;
    let merged = || merged(cli).map(Into::into);
    if kept.is_empty() {
        return Ok(cherry_pick::copying(cli).map(|copying| Settling {
            left_by: LeftBy::CherryPick(copying),
            merged: merged(),
            conflicted: Vec::new(),
        }));
    }
    let merged = merged();
    let left_by = match picking(cli) {
        Some(picking) => picking,
        None if is_stashs(cli, &kept)? => LeftBy::Stash,
        None => LeftBy::Unknown,
    };
    let kept_settled = match left_by {
        LeftBy::CherryPick(_) => true,
        LeftBy::Stash | LeftBy::Revert(_) => merged.is_some(),
        LeftBy::Unknown => false,
    };
    if !kept_settled && !conflicts::any(cli)? {
        return Ok(None);
    }
    Ok(Some(Settling {
        left_by,
        merged,
        conflicted: conflicts::paths(kept),
    }))
}

/// The tree Git last merged in the worktree, until the next commit, switch or reset.
pub(crate) fn merged(cli: &Runner<'_>) -> Option<String> {
    let tree = cli.git(&["rev-parse", "-q", "--verify", "AUTO_MERGE"]);
    tree.ok().map(|tree| text(&tree))
}

/// Forgets the settled conflicts, which then can't be reopened, and changes no file. Drops the
/// stash `popped` too, unless it's gone already. Fails while a conflict is left, for a cherry-pick,
/// and when something ended the ones `popped` left, since its changes may have gone with them.
pub(crate) fn end(cli: &Runner<'_>, popped: Option<&Popped>) -> Result<()> {
    if conflicts::any(cli)? {
        bail!("a conflict is left to settle");
    }
    if popped.is_some_and(|popped| merged(cli).as_deref() != Some(&*popped.merged)) {
        bail!("the stash's conflicts were ended by something else");
    }
    let picking = picking(cli);
    if let Some(LeftBy::CherryPick(_)) = picking {
        bail!("a cherry-pick ends with its commit");
    }
    cli.git(&["update-index", "--clear-resolve-undo"])?;
    let reverting = matches!(picking, Some(LeftBy::Revert(_)));
    if reverting && !revert::is_mid_sequence(cli)? {
        // Git would record how the conflicts were settled at the commit, for when they come back.
        cli.git(&["rerere"])?;
        revert::forget(cli)?;
    }
    match popped {
        Some(Popped { sha, .. }) if stash::list(cli)?.iter().any(|it| it.sha == *sha) => {
            stash::drop_stash(cli, sha)
        }
        _ => Ok(()),
    }
}

/// The commit Git is copying or undoing, which it names until the next commit.
fn picking(cli: &Runner<'_>) -> Option<LeftBy> {
    if let Some(copying) = cherry_pick::copying(cli) {
        return Some(LeftBy::CherryPick(copying));
    }
    let undone = cli.git(&["rev-parse", "-q", "--verify", "REVERT_HEAD"]);
    let undone = text(&undone.ok()?);
    Some(LeftBy::Revert(picked(
        &undone,
        merge::prepared_message(cli)?,
    )))
}

pub(crate) fn picked(sha: &str, message: String) -> Picked {
    Picked {
        sha: short_sha(sha).to_owned().into(),
        message: message.into(),
    }
}

/// Whether a stash has, for one of the files, both versions Git kept: theirs, and in the commit it
/// was made on, what both sides started from.
fn is_stashs(cli: &Runner<'_>, kept: &[Conflicting]) -> Result<bool> {
    let mut files = BTreeMap::<_, [Option<&str>; 2]>::new();
    for Conflicting { path, side, id } in kept {
        // `cat-file` reads one object a line.
        let Some(path) = path.to_str().filter(|path| !path.contains('\n')) else {
            continue;
        };
        let [base, theirs] = files.entry(path).or_default();
        match side {
            ConflictSide::Base => *base = Some(id),
            ConflictSide::Theirs => *theirs = Some(id),
            ConflictSide::Ours => {}
        }
    }
    // Of a file each side renamed, Git keeps our version under one name and theirs under another.
    files.retain(|_, versions| *versions != [None, None]);
    let stashes = stash::list(cli)?;
    let asked: String = (stashes.iter())
        .flat_map(|stash| files.keys().map(move |path| (&stash.sha, path)))
        .map(|(sha, path)| format!("{sha}^1:{path}\n{sha}:{path}\n"))
        .collect();
    if asked.is_empty() {
        return Ok(false);
    }
    let check = ["cat-file", "--batch-check=%(objectname)"];
    let found = text(&cli.git_with_input(&check, Some(asked.as_bytes()))?);
    // One that isn't there says so after its name.
    let found: Vec<_> = (found.lines())
        .map(|line| Some(line).filter(|line| !line.ends_with(" missing")))
        .collect();
    let mut found = found.chunks(2).zip(files.values().cycle());
    Ok(found.any(|(found, versions)| found == versions))
}

fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output).trim().to_owned()
}
