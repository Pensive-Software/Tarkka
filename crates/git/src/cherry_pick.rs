//! Commits the commit a cherry-pick stopped on, and goes on with the ones after it.

use std::{collections::HashSet, fs, path::PathBuf};

use anyhow::{Error, Result, anyhow, bail};
use encoding_rs::Encoding;
use model::{Copying, InProgress, LeftBy, Merged, Settling};

use crate::{command::Runner, conflicts, merge, parse, settling};

/// Commits the commit that stopped with `message`, as it's now settled, and goes on to the rest.
/// Stopping again, on the next commit that conflicts, isn't a failure.
pub(crate) fn go_on(cli: &Runner<'_>, message: &str) -> Result<Merged> {
    let in_progress = merge::in_progress(cli);
    let Some(
        in_progress @ InProgress::Settling(Settling {
            left_by: LeftBy::CherryPick(_),
            ..
        }),
    ) = in_progress
    else {
        bail!("no cherry-pick is in progress");
    };
    if conflicts::any(cli)? {
        bail!("a conflict is left to settle");
    }
    let Some(sha) = stopped_at(cli) else {
        bail!("something else ended the cherry-pick");
    };
    if has_staged(cli)? {
        commit(cli, message)?;
    } else if let Some(path) = left_unstaged(cli, &in_progress)? {
        bail!(
            "nothing is staged, but {} has changes. Stage it to commit it, or put it back as it \
             was to leave it out.",
            path.display()
        );
    } else {
        pass(cli, &sha, message)?;
    }
    carry_on(cli, sha)
}

/// The commit Git stopped at, until it's committed or its changes are all reset.
pub(crate) fn copying(cli: &Runner<'_>) -> Option<Copying> {
    let sha = stopped_at(cli)?;
    let run = run(cli);
    Some(Copying {
        more_follow: run.len() > 1 && sha.starts_with(&run[0]),
        was_empty: was_empty(cli, &sha),
        picked: settling::picked(&sha, message(cli)?),
    })
}

/// Goes on to what comes after the commit `done` in a run of several. One picked by itself in the
/// middle of a run isn't in it, and going on would then leave out the commit the run is at.
fn carry_on(cli: &Runner<'_>, mut done: String) -> Result<Merged> {
    while run(cli).first().is_some_and(|at| done.starts_with(at)) {
        let Err(error) = cli.git(&["cherry-pick", "--continue"]) else {
            break;
        };
        if conflicts::any(cli)? {
            return Ok(Merged::Conflicted);
        }
        let Some(next) = stopped_at(cli) else {
            return Err(refused(cli, error, &done));
        };
        if has_staged(cli)? {
            return Err(error);
        }
        // Git also stops at each that changes nothing here.
        let message = message(cli).unwrap_or_default();
        pass(cli, &next, &message)?;
        done = next;
    }
    Ok(Merged::Done)
}

/// Adds to `error` how to go on from the commit Git was refused after `done`, such as a merge, or one
/// that adds a file that's there untracked. Git is then at it with nothing in progress, and would
/// take it for done.
fn refused(cli: &Runner<'_>, error: Error, done: &str) -> Error {
    let run = run(cli);
    let Some(at) = run.first().filter(|at| !done.starts_with(*at)) else {
        return error;
    };
    let mut pick = "git cherry-pick".to_owned();
    for (flag, option) in [(" -x", "record-origin"), (" -s", "signoff")] {
        if option_of(cli, option).is_some() {
            pick += flag;
        }
    }
    let second_parent = format!("{at}^2");
    if cli
        .git(&["rev-parse", "-q", "--verify", &second_parent])
        .is_ok()
    {
        let parent = option_of(cli, "mainline").unwrap_or("1".to_owned());
        pick += &format!(" -m {parent}");
    }
    anyhow!(
        "{error:#}\n\nThe commits before {at} are done. To go on, run `{pick} {at} && git \
         cherry-pick --continue` in a terminal. `--continue` on its own would leave {at} out."
    )
}

/// What the run of several was started with for `option`, by the name Git keeps it under.
fn option_of(cli: &Runner<'_>, option: &str) -> Option<String> {
    let options = text(
        &cli.git(&["rev-parse", "--git-path", "sequencer/opts"])
            .ok()?,
    );
    let option = format!("options.{option}");
    let value = cli.git(&["config", "--file", &options, &option]);
    value.ok().map(|value| text(&value))
}

/// Commits what's staged, or nothing but `message`, as it's typed: a line that starts as Git's
/// comments do stays.
fn commit(cli: &Runner<'_>, message: &str) -> Result<()> {
    let mut commit = Vec::new();
    if encoding(cli).is_some() {
        commit = vec!["-c", "i18n.commitEncoding=UTF-8"];
    }
    commit.extend([
        "commit",
        "-q",
        "--allow-empty",
        "--cleanup=whitespace",
        "--file=-",
    ]);
    cli.git_with_input(&commit, Some(message.as_bytes()))
        .map(drop)
}

/// Git's message for the commit it stopped at. Its own can have lines that look like Git's comments,
/// such as a title that starts with an issue's number.
fn message(cli: &Runner<'_>) -> Option<String> {
    let wrote = merge::wrote_message(cli)?;
    let wrote = match encoding(cli) {
        Some(encoding) => encoding.decode(&wrote).0,
        None => String::from_utf8_lossy(&wrote),
    };
    Some(without_conflicts(&wrote))
}

/// The encoding the repository has for messages, when it says.
fn encoding(cli: &Runner<'_>) -> Option<&'static Encoding> {
    let name = cli.git(&["config", "i18n.commitEncoding"]).ok()?;
    Encoding::for_label(&name)
}

/// What Git `wrote` without its list of the conflicted files at the end, which starts with whatever
/// character the repository has for comments, and has a line of scissors over it when that's how
/// messages are cleaned up.
fn without_conflicts(wrote: &str) -> String {
    let lines: Vec<&str> = wrote.trim_end().lines().collect();
    let is_listed = |comment: &str, line: &&str| {
        line.strip_prefix(comment)
            .is_some_and(|it| it.starts_with('\t'))
    };
    let starts_list = |at: &usize| {
        let (comment, listed) = (lines[*at].strip_suffix(" Conflicts:"), &lines[at + 1..]);
        let is_list = |comment| listed.iter().all(|it| is_listed(comment, it));
        !listed.is_empty() && comment.is_some_and(is_list)
    };
    let end = (0..lines.len()).rev().find(starts_list);
    let message = &lines[..end.unwrap_or(lines.len())];
    let scissors =
        |line: &&str| line.ends_with(" ------------------------ >8 ------------------------");
    let cut = message.iter().rposition(scissors).filter(|_| end.is_some());
    message[..cut.unwrap_or(message.len())]
        .join("\n")
        .trim()
        .to_owned()
}

/// Ends the copy of the commit `sha`, which changes nothing here. One that never changed anything is
/// kept, as a rebase keeps it.
fn pass(cli: &Runner<'_>, sha: &str, message: &str) -> Result<()> {
    if was_empty(cli, sha) {
        return commit(cli, message);
    }
    // Git would record how its conflicts were settled at the commit, for when they come back.
    cli.git(&["rerere"])?;
    // `--skip` would go on with a run, and throw away what's staged.
    cli.git(&["reset", "--quiet"]).map(drop)
}

/// A file that the commit that stopped changes, and that has changes here. With nothing staged,
/// they were left out. Without any, it was settled to what was here before.
fn left_unstaged(cli: &Runner<'_>, in_progress: &InProgress) -> Result<Option<PathBuf>> {
    let mut changes: HashSet<_> = merge::brought_in(cli, in_progress).unwrap_or_default();
    changes.extend(in_progress.conflicted().iter().cloned());
    let status = ["status", "--porcelain", "-z", "--untracked-files=all"];
    let status = cli.git(&status)?;
    // Each has its two letters and a space before it.
    let mut edited = status.split(|&byte| byte == 0).filter_map(|it| it.get(3..));
    Ok(edited.find_map(|path| changes.take(&PathBuf::from(parse::os_string(path)))))
}

fn stopped_at(cli: &Runner<'_>) -> Option<String> {
    let sha = cli.git(&["rev-parse", "-q", "--verify", "CHERRY_PICK_HEAD"]);
    sha.ok().map(|sha| text(&sha))
}

/// The shortened SHAs of the commits Git has left to pick in a run of several, from the last one it
/// tried.
fn run(cli: &Runner<'_>) -> Vec<String> {
    let list = cli.git(&["rev-parse", "--git-path", "sequencer/todo"]);
    let list = list.and_then(|list| Ok(fs::read(cli.dir().join(text(&list)))?));
    let list = text(&list.unwrap_or_default());
    let picks = list.lines().filter_map(|line| line.strip_prefix("pick "));
    let shas = picks.filter_map(|pick| pick.split_whitespace().next());
    shas.map(str::to_owned).collect()
}

/// Whether the commit `sha` changes nothing where it was made.
fn was_empty(cli: &Runner<'_>, sha: &str) -> bool {
    let first_parent = "--diff-merges=first-parent";
    cli.git(&["diff-tree", "--root", first_parent, "--quiet", sha])
        .is_ok()
}

fn has_staged(cli: &Runner<'_>) -> Result<bool> {
    let staged = [
        "diff-index",
        "--cached",
        "--name-only",
        "--ignore-submodules=none",
        "HEAD",
    ];
    Ok(!cli.git(&staged)?.is_empty())
}

fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output).trim().to_owned()
}
