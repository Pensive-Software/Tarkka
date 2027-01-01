//! Brings in the upstream's new commits and sends it the branch's own.

use anyhow::{Result, bail};
use model::{Merged, Reconcile};

use crate::{
    command::{GitFailed, Runner},
    conflicts, merge,
};

/// Returns whether a remote branch moved.
pub(crate) fn fetch(cli: &Runner<'_>) -> Result<bool> {
    let remote_branches = || {
        let format = "--format=%(objectname) %(refname)";
        cli.git(&["for-each-ref", format, "refs/remotes"])
    };
    let before = remote_branches()?;
    cli.git(&["fetch", "--quiet"])?;
    Ok(remote_branches()? != before)
}

/// `None` before the first commit.
fn head(cli: &Runner<'_>) -> Option<Vec<u8>> {
    cli.git(&["rev-parse", "-q", "--verify", "HEAD"]).ok()
}

/// Moves the branch up to its upstream. A branch that has diverged is refused rather than merged
/// or rebased, whatever `pull.rebase` says, so nothing changes that the user didn't ask for.
/// Returns whether the branch moved.
pub(crate) fn pull(cli: &Runner<'_>) -> Result<bool> {
    let before = head(cli);
    cli.git(&["pull", "--quiet", "--ff-only", "--no-rebase"])?;
    Ok(head(cli) != before)
}

/// Brings in an upstream the branch has diverged from, as `how` says and whatever `pull.rebase`
/// says. Stopping on conflicts leaves the merge or the rebase to finish. Any other failure is
/// Git's error.
pub(crate) fn pull_with(cli: &Runner<'_>, how: Reconcile) -> Result<Merged> {
    let how = match how {
        Reconcile::Merge => &["--no-rebase", "--no-edit"][..],
        Reconcile::Rebase => &["--rebase"],
    };
    let conflicted = conflicts::any(cli)?;
    let before = head(cli);
    // The apply backend keeps a stopped rebase where `rebase::rebasing` doesn't look.
    let pull = ["-c", "rebase.backend=merge", "pull", "--quiet"];
    match cli.git(&[&pull[..], how].concat()) {
        Ok(_) if head(cli) == before => Ok(Merged::UpToDate),
        Ok(_) => Ok(Merged::Done),
        Err(_) if merge::in_progress(cli).is_some() && conflicts::stopped_on(cli, conflicted)? => {
            Ok(Merged::Conflicted)
        }
        Err(error) => Err(error),
    }
}

/// Sends the branch's commits to its upstream. A branch with none yet gets one of the same name
/// on `origin`, or on the only remote when there's no `origin`. Returns false when there was
/// nothing to send.
pub(crate) fn push(cli: &Runner<'_>) -> Result<bool> {
    let upstream = [
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ];
    if cli.git(&upstream).is_ok() {
        return push_to_upstream(cli);
    }
    let listed = cli.git(&["remote"])?;
    let listed = String::from_utf8_lossy(&listed);
    let remotes: Vec<&str> = listed.lines().collect();
    let remote = match remotes.as_slice() {
        [] => bail!("the repository has no remote to push to"),
        [only] => *only,
        _ if remotes.contains(&"origin") => "origin",
        _ => bail!(
            "the branch has no upstream, and there's no `origin` among {}",
            remotes.join(", ")
        ),
    };
    cli.git(&["push", "--quiet", "--set-upstream", remote, "HEAD"])?;
    Ok(true)
}

/// What it sent can be a tag, or go where no remote branch follows it, so only Git can tell.
fn push_to_upstream(cli: &Runner<'_>) -> Result<bool> {
    let pushed = cli.git(&["push", "--porcelain"]).map_err(|mut error| {
        if let Some(failed) = error.downcast_mut::<GitFailed>() {
            let refused = failed.stdout.lines().filter_map(refusal);
            let refused: Vec<_> = refused.chain([failed.reason.clone()]).collect();
            failed.reason = refused.join("\n");
        }
        error
    })?;
    let sent = |line: &[u8]| matches!(line, [b' ' | b'+' | b'-' | b'*', b'\t', ..]);
    Ok(pushed.split(|&byte| byte == b'\n').any(sent))
}

/// Why a branch was refused, as Git words it without `--porcelain`, which has it only on stdout.
fn refusal(line: &str) -> Option<String> {
    let (refs, why) = line.strip_prefix("!\t")?.split_once('\t')?;
    let (status, reason) = why.split_at(why.find(']')? + 1);
    let refs = refs.replace("refs/heads/", "").replace(':', " -> ");
    Some(format!("! {status} {refs}{reason}"))
}
