//! The `git` commands this backend runs, each next to the parser for what it prints.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use model::{Branch, CommitChanges, ConflictSide, FileChange, FileStatus, Tracking};

pub(crate) const WORKTREES: &[&str] = &["worktree", "list", "--porcelain", "-z"];

pub(crate) struct ListedWorktree {
    pub path: PathBuf,
    /// The commit checked out, or `None` before the first commit.
    pub head: Option<String>,
    pub branch: Option<String>,
    /// False for a bare repository's own entry, and for a worktree Git knows is gone.
    pub checked_out: bool,
}

pub(crate) fn worktrees(output: &[u8]) -> Vec<ListedWorktree> {
    let mut worktrees = Vec::new();
    for field in output.split(|&byte| byte == 0) {
        if let Some(path) = field.strip_prefix(b"worktree ") {
            worktrees.push(ListedWorktree {
                path: path_from(path),
                head: None,
                branch: None,
                checked_out: true,
            });
            continue;
        }
        let Some(worktree) = worktrees.last_mut() else {
            continue;
        };
        if let Some(head) = field.strip_prefix(b"HEAD ") {
            worktree.head = real_id(head).map(|id| String::from_utf8_lossy(id).into_owned());
        } else if let Some(branch) = field.strip_prefix(b"branch refs/heads/") {
            worktree.branch = Some(String::from_utf8_lossy(branch).into_owned());
        } else if field == b"bare" || field.starts_with(b"prunable") {
            worktree.checked_out = false;
        }
    }
    worktrees
}

/// `None` for the all zeros Git prints as the id of nothing, such as a file that was deleted or the
/// HEAD of a branch with no commits.
fn real_id(id: &[u8]) -> Option<&[u8]> {
    id.iter().any(|&byte| byte != b'0').then_some(id)
}

pub(crate) const BRANCHES: &[&str] = &[
    "for-each-ref",
    "--format=%(refname:strip=2)%00%(committerdate:unix)%00%(upstream)%00%(upstream:track,nobracket)",
    "refs/heads",
];

pub(crate) fn branches(output: &[u8]) -> impl Iterator<Item = Branch> {
    output.split(|&byte| byte == b'\n').filter_map(|line| {
        let line = String::from_utf8_lossy(line);
        let mut fields = line.split('\0');
        let name = fields.next()?;
        let seconds = fields.next()?.trim().parse().ok()?;
        let (upstream, track) = (fields.next()?, fields.next()?);
        Some(Branch {
            name: name.to_owned().into(),
            last_commit: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
            upstream: (!upstream.is_empty()).then(|| tracking(track)),
        })
    })
}

/// Reads `%(upstream:track,nobracket)`, such as `ahead 1, behind 2`, `gone`, or nothing when the
/// branch and its upstream are level.
fn tracking(track: &str) -> Tracking {
    if track == "gone" {
        return Tracking::Gone;
    }
    let count = |word: &str| {
        let mut parts = track.split(", ");
        let part = parts.find_map(|part| part.strip_prefix(word)?.strip_prefix(' '));
        part.and_then(|count| count.parse().ok()).unwrap_or(0)
    };
    Tracking::Counts {
        ahead: count("ahead"),
        behind: count("behind"),
    }
}

pub(crate) const REMOTE_BRANCHES: &[&str] = &[
    "for-each-ref",
    "--format=%(refname:strip=2)%00%(committerdate:unix)",
    "refs/remotes",
];

/// `log.showSignature` would run the signing program on every commit and print what it says.
const LOG: &[&str] = &["log", "--no-show-signature"];

pub(crate) fn commit_times_args<'a>(commits: &[&'a str]) -> Vec<&'a str> {
    each_commit_args("--format=%H%x00%ct", commits)
}

pub(crate) fn commit_titles_args<'a>(commits: &[&'a str]) -> Vec<&'a str> {
    each_commit_args("--format=%H%x00%s", commits)
}

fn each_commit_args<'a>(format: &'a str, commits: &[&'a str]) -> Vec<&'a str> {
    let options = ["--no-walk=unsorted", format, "--end-of-options"];
    [LOG, &options, commits].concat()
}

pub(crate) fn commit_titles(output: &[u8]) -> HashMap<String, String> {
    let listed = String::from_utf8_lossy(output);
    let named = listed.lines().filter_map(|line| line.split_once('\0'));
    named
        .map(|(sha, title)| (sha.to_owned(), title.to_owned()))
        .collect()
}

pub(crate) fn named_times(output: &[u8]) -> impl Iterator<Item = (String, SystemTime)> {
    output.split(|&byte| byte == b'\n').filter_map(|line| {
        let separator = line.iter().position(|&byte| byte == 0)?;
        let (name, seconds) = (&line[..separator], &line[separator + 1..]);
        let seconds = std::str::from_utf8(seconds).ok()?.trim().parse().ok()?;
        Some((
            String::from_utf8_lossy(name).into_owned(),
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        ))
    })
}

/// Leaves out a submodule whose only changes are to its files. Git would look inside it for those,
/// running what the submodule's own config names. A submodule whose commit changed still shows.
/// Only a restricted repository needs it.
pub(crate) const NO_SUBMODULE_FILES: &str = "--ignore-submodules=dirty";

pub(crate) const UNCOMMITTED: &[&str] = &[
    "status",
    "--porcelain=v2",
    "-z",
    "--untracked-files=all",
    "--find-renames",
];

pub(crate) fn uncommitted(output: &[u8]) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut fields = output.split(|&byte| byte == 0);
    while let Some(entry) = fields.next() {
        let (kind, rest) = (entry.first(), entry.get(2..).unwrap_or_default());
        let file = match kind {
            // `1 XY sub mH mI mW hH hI path`
            Some(b'1') => {
                let (letters, path) = (rest.get(..2), nth_rest(rest, 7));
                letters.zip(path).map(|(letters, path)| {
                    let (index, worktree) = sides(letters);
                    file(path, None, index, worktree)
                })
            }
            // `2 XY sub mH mI mW hH hI Xscore path`, then the old path as its own field.
            Some(b'2') => {
                let from = fields.next().map(path_from);
                let (letters, path) = (rest.get(..2), nth_rest(rest, 8));
                letters.zip(path).map(|(letters, path)| {
                    let (index, worktree) = sides(letters);
                    file(path, from, index, worktree)
                })
            }
            // `u XY sub m1 m2 m3 mW h1 h2 h3 path`
            Some(b'u') => {
                nth_rest(rest, 9).map(|path| file(path, None, None, Some(FileStatus::Conflicted)))
            }
            Some(b'?') => {
                // `git rm --cached` lists a file as deleted and untracked both. It's one file.
                let path = path_from(rest);
                if let Some(deleted) = files.iter_mut().find(|file| file.path == path) {
                    deleted.worktree = Some(FileStatus::Untracked);
                    None
                } else {
                    Some(file(rest, None, None, Some(FileStatus::Untracked)))
                }
            }
            _ => None,
        };
        files.extend(file);
    }
    files
}

fn sides(letters: &[u8]) -> (Option<FileStatus>, Option<FileStatus>) {
    (status(letters[0]), status(letters[1]))
}

/// A status letter as `git status` and `git log --raw` print it. Type changes count as
/// modified, and copies as added.
fn status(letter: u8) -> Option<FileStatus> {
    match letter {
        b'M' | b'T' => Some(FileStatus::Modified),
        b'A' | b'C' => Some(FileStatus::Added),
        b'D' => Some(FileStatus::Deleted),
        b'R' => Some(FileStatus::Renamed),
        b'U' => Some(FileStatus::Conflicted),
        _ => None,
    }
}

fn file(
    path: &[u8],
    renamed_from: Option<PathBuf>,
    index: Option<FileStatus>,
    worktree: Option<FileStatus>,
) -> FileChange {
    FileChange {
        renamed_from,
        index,
        worktree,
        ..FileChange::at(path_from(path))
    }
}

/// What follows the `n`th space, which for a status entry is the path, spaces and all.
fn nth_rest(entry: &[u8], n: usize) -> Option<&[u8]> {
    let mut rest = entry;
    for _ in 0..n {
        let space = rest.iter().position(|&byte| byte == b' ')?;
        rest = &rest[space + 1..];
    }
    Some(rest)
}

/// After `diff` or `diff-index`, and followed by what to compare with.
pub(crate) const LINE_COUNTS: &[&str] = &["-M", "--numstat", "-z"];

pub(crate) fn line_counts(output: &[u8]) -> HashMap<PathBuf, (usize, usize)> {
    let mut counts = HashMap::new();
    let mut fields = output.split(|&byte| byte == 0);
    while let Some(field) = fields.next() {
        if let Some((count, path)) = numstat(field, &mut fields) {
            counts.insert(path, count);
        }
    }
    counts
}

/// One `--numstat -z` entry that starts with `field`: `added\tremoved\tpath`, or for a rename,
/// `added\tremoved\t` with the old and new paths as the next two fields. A binary file counts
/// no lines.
fn numstat<'a>(
    field: &[u8],
    fields: &mut impl Iterator<Item = &'a [u8]>,
) -> Option<((usize, usize), PathBuf)> {
    let mut parts = field.splitn(3, |&byte| byte == b'\t');
    let added = parts.next()?;
    let removed = parts.next()?;
    let path = parts.next()?;
    let count = |digits: &[u8]| {
        std::str::from_utf8(digits)
            .ok()
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(0)
    };
    let path = if path.is_empty() {
        fields.next()?;
        fields.next()?
    } else {
        path
    };
    Some(((count(added), count(removed)), path_from(path)))
}

/// Separates commits in `log`'s output, ahead of each one's fields.
const RECORD: u8 = 0x1e;
/// Separates a commit's fields.
const FIELD: u8 = 0x1f;

/// Lists the commits in the range that `picked` names, or only `count` of them. The commits a merge
/// brought in are listed as well as the merge. [`log`] puts them in order, since `--date-order` reads
/// the whole history first when the repository has no commit graph.
pub(crate) fn log_args(count: Option<usize>, picked: &[String]) -> Vec<String> {
    let options = ["--format=%x1e%H%x1f%P%x1f%aN%x1f%s%x1f%b"];
    let mut args: Vec<String> = LOG.iter().chain(&options).map(|&arg| arg.into()).collect();
    args.extend(count.map(|count| format!("--max-count={count}")));
    args.extend_from_slice(picked);
    args.push("--".into());
    args
}

pub(crate) struct LoggedCommit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub title: String,
    pub description: Option<String>,
}

impl LoggedCommit {
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }
}

/// The commits [`log_args`] lists, newest first but never a commit before its children.
pub(crate) fn log(output: &[u8]) -> Vec<LoggedCommit> {
    let commits = output.split(|&byte| byte == RECORD).filter_map(|record| {
        let mut fields = record.split(|&byte| byte == FIELD);
        let mut text = || {
            let text = String::from_utf8_lossy(fields.next()?.trim_ascii());
            Some(text.into_owned())
        };
        let sha = text()?;
        let parents = text()?.split_ascii_whitespace().map(Into::into).collect();
        Some(LoggedCommit {
            sha,
            parents,
            author: text()?,
            title: text()?,
            description: text().filter(|body| !body.is_empty()),
        })
    });
    after_children(commits.collect())
}

/// Git lists commits by date alone, which puts one before its child when both were made in the same
/// second or a clock was wrong.
fn after_children(mut commits: VecDeque<LoggedCommit>) -> Vec<LoggedCommit> {
    let mut children: HashMap<String, usize> = HashMap::new();
    for parent in commits.iter().flat_map(|commit| &commit.parents) {
        *children.entry(parent.clone()).or_default() += 1;
    }
    let mut ordered = Vec::with_capacity(commits.len());
    let next = |commits: &mut VecDeque<LoggedCommit>, children: &HashMap<String, usize>| {
        let ready = |commit: &LoggedCommit| children.get(&commit.sha).is_none_or(|&left| left == 0);
        let at = commits.iter().position(ready)?;
        commits.remove(at)
    };
    while let Some(commit) = next(&mut commits, &children) {
        for parent in &commit.parents {
            children.entry(parent.clone()).and_modify(|left| *left -= 1);
        }
        ordered.push(commit);
    }
    ordered
}

/// Lists what the commit at `sha` changes from its first parent, so a merge's files are everything
/// it brought in, after its title and description.
pub(crate) fn commit_args(sha: &str) -> Vec<&str> {
    let options = [
        "--no-walk",
        "-z",
        "--diff-merges=first-parent",
        "--root",
        "-M",
        "--raw",
        "--numstat",
        "--format=%s%x1f%b",
        "--end-of-options",
    ];
    [LOG, &options, &[sha, "--"]].concat()
}

pub(crate) fn commit(output: &[u8]) -> CommitChanges {
    let message_end = output.iter().position(|&byte| byte == 0);
    let (message, files) = output.split_at(message_end.unwrap_or(output.len()));
    let mut message = message.split(|&byte| byte == FIELD);
    let mut text = || {
        let text = message.next().unwrap_or_default().trim_ascii();
        String::from_utf8_lossy(text).into_owned()
    };
    CommitChanges {
        title: text().into(),
        description: Some(text()).filter(|it| !it.is_empty()).map(Into::into),
        files: compared_files(files.get(1..).unwrap_or_default()).into(),
    }
}

/// Lists the paths of the files that any of `commits` changes. Without any, Git would read HEAD.
pub(crate) fn changed_paths_args<'a>(commits: &[&'a str]) -> Vec<&'a str> {
    let options = [
        "--no-walk=unsorted",
        "-z",
        "--root",
        "-M",
        "--name-only",
        "--format=",
        "--end-of-options",
    ];
    [LOG, &options, commits, &["--"]].concat()
}

pub(crate) fn changed_paths(output: &[u8]) -> HashSet<PathBuf> {
    let paths = output.split(|&byte| byte == 0);
    let paths = paths.filter(|path| !path.is_empty());
    paths.map(path_from).collect()
}

struct Raw<'a> {
    path: &'a [u8],
    renamed_from: Option<PathBuf>,
    letter: u8,
    /// The contents it leaves the file with, unless it deletes it.
    id: Option<&'a [u8]>,
}

/// The `--raw` entry that starts with `field`: `:modes ids STATUS` then its path, or for a rename
/// or copy its old and new paths, as the next `fields`.
fn raw<'a>(field: &'a [u8], fields: &mut impl Iterator<Item = &'a [u8]>) -> Option<Raw<'a>> {
    let mut parts = field.strip_prefix(b":")?.rsplit(|&byte| byte == b' ');
    let letter = *parts.next()?.first()?;
    let id = real_id(parts.next()?);
    let from = match letter {
        b'R' | b'C' => fields.next().map(path_from),
        _ => None,
    };
    Some(Raw {
        path: fields.next()?,
        renamed_from: from.filter(|_| letter == b'R'),
        letter,
        id,
    })
}

pub(crate) const DIFFERENCES: &[&str] = &["diff-tree", "-r", "-z", "-M", "--raw"];

pub(crate) struct Difference {
    pub path: PathBuf,
    pub renamed_from: Option<PathBuf>,
    /// Its contents, unless it's deleted.
    pub id: Option<String>,
}

pub(crate) fn differences(output: &[u8]) -> Vec<Difference> {
    let mut fields = output.split(|&byte| byte == 0);
    let mut differences = Vec::new();
    while let Some(field) = fields.next() {
        differences.extend(raw(field, &mut fields).map(|raw| Difference {
            path: path_from(raw.path),
            renamed_from: raw.renamed_from,
            id: raw.id.map(|id| String::from_utf8_lossy(id).into_owned()),
        }));
    }
    differences
}

/// The files in `--raw` entries followed by the `--numstat` entries for the same files.
pub(crate) fn compared_files(entries: &[u8]) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut by_path = HashMap::new();
    let mut fields = entries.split(|&byte| byte == 0);
    while let Some(field) = fields.next() {
        let field = field.trim_ascii_start();
        if let Some(Raw {
            path,
            renamed_from,
            letter,
            ..
        }) = raw(field, &mut fields)
        {
            by_path.insert(path_from(path), files.len());
            files.push(file(path, renamed_from, status(letter), None));
        } else if let Some(((added, removed), path)) = numstat(field, &mut fields)
            && let Some(&index) = by_path.get(&path)
        {
            files[index].added = added;
            files[index].removed = removed;
        }
    }
    files
}

/// Lists each side Git keeps of a conflicted file, with `--unmerged` for the conflicts left and
/// `--resolve-undo` for the settled ones.
pub(crate) const CONFLICTS: &[&str] = &["--literal-pathspecs", "ls-files", "-z"];

pub(crate) struct Conflicting {
    pub path: PathBuf,
    pub side: ConflictSide,
    pub id: String,
}

/// Reads `CONFLICTS`, whose entries are `mode id stage`, a tab and the path.
pub(crate) fn conflicts(output: &[u8]) -> impl Iterator<Item = Conflicting> {
    output.split(|&byte| byte == 0).filter_map(|entry| {
        let (fields, path) = split_tab(entry)?;
        let fields = String::from_utf8_lossy(fields);
        let mut fields = fields.split(' ').skip(1);
        let id = fields.next()?.to_owned();
        let side = match fields.next()? {
            "1" => ConflictSide::Base,
            "2" => ConflictSide::Ours,
            "3" => ConflictSide::Theirs,
            _ => return None,
        };
        Some(Conflicting {
            path: path_from(path),
            side,
            id,
        })
    })
}

/// What `git update-index -z --index-info` takes to put back `kept`, the sides `CONFLICTS` listed
/// of one settled file: first an entry with a mode of 0, which takes the settled file out.
pub(crate) fn put_back(kept: &[u8]) -> Option<Vec<u8>> {
    let (fields, path) = split_tab(kept.split(|&byte| byte == 0).next()?)?;
    let id = fields.split(|&byte| byte == b' ').nth(1)?;
    let mut input = b"0 ".to_vec();
    input.resize(input.len() + id.len(), b'0');
    input.extend([b"\t", path, b"\0", kept].concat());
    Some(input)
}

fn split_tab(entry: &[u8]) -> Option<(&[u8], &[u8])> {
    let tab = entry.iter().position(|&byte| byte == b'\t')?;
    Some((&entry[..tab], &entry[tab + 1..]))
}

/// Git prints paths as the file system stores them, which on Unix need not be UTF-8.
fn path_from(bytes: &[u8]) -> PathBuf {
    os_string(bytes).into()
}

/// Lists the files at some paths in a commit, for [`blobs`]. The paths are taken literally.
pub(crate) const BLOBS: &[&str] = &["--literal-pathspecs", "ls-tree", "-z", "--full-tree"];

/// Each file's path and the id of its contents. A submodule, whose object is a commit, and a
/// folder are left out.
pub(crate) fn blobs(output: &[u8]) -> impl Iterator<Item = (PathBuf, String)> + '_ {
    // Each entry is `<mode> <type> <id>\t<path>`.
    let entries = output.split(|&byte| byte == 0);
    entries.filter_map(|entry| {
        let (object, path) = split_tab(entry)?;
        let (_, id) = str::from_utf8(object).ok()?.split_once(" blob ")?;
        Some((path_from(path), id.to_owned()))
    })
}

/// Bytes Git printed, such as a path or a config key, as the OS takes them back. On Unix those
/// need not be UTF-8.
pub(crate) fn os_string(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        OsStr::from_bytes(bytes).to_owned()
    }
    #[cfg(not(unix))]
    {
        String::from_utf8_lossy(bytes).into_owned().into()
    }
}

#[cfg(test)]
mod tests;
