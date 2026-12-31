//! Asks Git which commit each line of a file is from.

use std::{
    collections::HashMap,
    ffi::OsString,
    time::{Duration, SystemTime},
};

use anyhow::{Context as _, Result};
use model::{Blame, Blamed, LineCommit};

use crate::command::Runner;

const BLAME: &[&str] = &[
    "blame",
    "--porcelain",
    // Otherwise a root commit's lines are marked as those before `since` are.
    "--root",
    // A text conversion runs a program, and its lines aren't the file's.
    "--no-textconv",
];

pub(crate) fn blame(cli: &Runner<'_>, file: &Blamed) -> Result<Blame> {
    let revisions = match &file.since {
        Some(since) => format!("{since}..{}", file.commit),
        None => file.commit.clone(),
    };
    let run = |options: &[&str]| {
        let mut args: Vec<OsString> = BLAME.iter().chain(options).map(OsString::from).collect();
        args.extend([revisions.as_str().into(), "--".into(), (&file.path).into()]);
        cli.git(&args)
    };
    const IGNORE_NONE: &[&str] = &["--no-ignore-revs-file"];
    let printed = match &file.since {
        // A commit that's passed over leaves the lines it added to what came before `since`.
        Some(_) => run(IGNORE_NONE),
        // Git gives up when it can't read the list of commits to pass over that
        // `blame.ignoreRevsFile` names, as in a repository without one when the user's own config
        // names it.
        None => run(&[]).or_else(|_| run(IGNORE_NONE)),
    };
    parse(&printed?).context("couldn't read what `git blame` printed")
}

/// Reads `--porcelain`: for each line, its commit's id, then what's known of the commit the first
/// time it's named, then the line itself after a tab.
fn parse(printed: &[u8]) -> Option<Blame> {
    let mut commits: Vec<LineCommit> = Vec::new();
    // `None` for a commit at or before `since`.
    let mut known: HashMap<&[u8], Option<usize>> = HashMap::new();
    let mut lines = Vec::new();
    let mut printed = printed.split(|&byte| byte == b'\n').peekable();
    while let Some(header) = printed.next_if(|line| !line.is_empty()) {
        let sha = header.split(|&byte| byte == b' ').next()?;
        let mut details = HashMap::new();
        loop {
            let line = printed.next()?;
            if line.starts_with(b"\t") {
                break;
            }
            let space = line.iter().position(|&byte| byte == b' ');
            let (name, value) = line.split_at(space.unwrap_or(line.len()));
            details.insert(name, value.trim_ascii_start());
        }
        let commit = match known.get(sha) {
            Some(commit) => *commit,
            None => {
                let commit = match details.contains_key(&b"boundary"[..]) {
                    true => None,
                    false => {
                        commits.push(line_commit(sha, &details)?);
                        Some(commits.len() - 1)
                    }
                };
                known.insert(sha, commit);
                commit
            }
        };
        lines.push(commit);
    }
    Some(Blame::new(commits, lines))
}

fn line_commit(sha: &[u8], details: &HashMap<&[u8], &[u8]>) -> Option<LineCommit> {
    let text = |name: &str| {
        let value = details.get(name.as_bytes())?;
        Some(String::from_utf8_lossy(value).into_owned())
    };
    let email = text("author-mail")?;
    let email = email.trim_start_matches('<').trim_end_matches('>');
    // Git allows a time before 1970, which counts as then.
    let seconds = text("author-time")?.parse::<i64>().ok()?;
    let seconds = u64::try_from(seconds).unwrap_or_default();
    Some(LineCommit {
        sha: String::from_utf8_lossy(sha).into_owned().into(),
        title: text("summary").unwrap_or_default().into(),
        author: text("author")?.into(),
        email: email.to_owned().into(),
        written: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
    })
}
