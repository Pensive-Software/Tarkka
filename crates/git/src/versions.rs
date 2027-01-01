//! Reads both versions of changed files, all of the committed ones with a single `git cat-file`.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use model::{ChangedFile, FileOrigin, FileSource, FileVersions, Source, Version};

use crate::{changes::resolve, command::Runner, parse, random_hex};

/// How many bytes of paths one command takes, which leaves room on Windows, where a whole command
/// has to fit in 32,767 characters.
const MAX_PATH_BYTES: usize = 16 * 1024;

pub(crate) fn versions(
    cli: &Runner<'_>,
    source: &Source,
    files: &[ChangedFile],
) -> Result<Vec<Result<FileVersions>>> {
    let old_paths: Vec<_> = files.iter().map(ChangedFile::old_path).collect();
    let old = match source {
        Source::Uncommitted => "HEAD".to_owned(),
        Source::Commit(sha) => format!("{sha}^"),
        Source::Between { from, .. } => from.to_string(),
        Source::Supplied { file, .. } => bail!("{} isn't in the repository", file.name),
    };
    let old = Tree::read(cli, &old, &old_paths)?;
    let paths: Vec<_> = files.iter().map(|file| file.path.as_path()).collect();
    let new = source.commit().map(|sha| Tree::read(cli, sha, &paths));
    let new = new.transpose()?;
    let wanted: Vec<_> = (files.iter())
        .flat_map(|file| {
            let new = new.as_ref().and_then(|new| new.blob(&file.path));
            [old.blob(file.old_path()), new].into_iter().flatten()
        })
        .collect();
    let mut read = blobs(cli, &wanted).into_iter();
    let mut committed = |tree: &Tree, path: &Path| match tree.blob(path) {
        Some(_) => read.next().expect("every blob was asked for"),
        None => Ok(Version::Missing),
    };
    let versions = files.iter().map(|file| {
        // Both are taken before either can fail, so the next file's stay next.
        let old_version = committed(&old, file.old_path());
        let (new_version, new_origin) = match &new {
            Some(new) => (committed(new, &file.path), new.origin()),
            None => (read_file(cli.dir(), &file.path), FileOrigin::Worktree),
        };
        Ok(FileVersions {
            old: old_version?,
            new: new_version?,
            old_source: FileSource {
                path: file.old_path().to_path_buf(),
                origin: old.origin(),
            },
            new_source: FileSource {
                path: file.path.clone(),
                origin: new_origin,
            },
        })
    });
    Ok(versions.collect())
}

/// The file at `path` in the worktree. A link to a folder has the path it leads to as its text, as
/// it does in a commit. A submodule or nested repository is a folder, with no text of its own, so
/// it's missing.
pub(crate) fn read_file(worktree: &Path, path: &Path) -> Result<Version> {
    let full = worktree.join(path);
    if full.is_dir() {
        return Ok(match fs::read_link(&full) {
            Ok(target) => Version::Text(target.to_string_lossy().into_owned()),
            Err(_) => Version::Missing,
        });
    }
    match fs::read(full) {
        Ok(bytes) => Ok(Version::from_bytes(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Version::Missing),
        Err(error) => Err(error).with_context(|| format!("couldn't read {}", path.display())),
    }
}

/// Where a commit keeps the files asked for.
struct Tree {
    /// None for a revision that doesn't exist, such as HEAD before the first commit or the parent
    /// of a root commit, which has no files.
    commit: Option<String>,
    blobs: HashMap<PathBuf, String>,
}

impl Tree {
    /// Finds the files at `paths` in `revision`. A submodule there is a commit, not a file, so it
    /// isn't among them.
    fn read(cli: &Runner<'_>, revision: &str, paths: &[&Path]) -> Result<Self> {
        let mut tree = Self {
            commit: None,
            blobs: HashMap::new(),
        };
        let commit = match cli.git(&["rev-parse", "--verify", &format!("{revision}^{{commit}}")]) {
            Ok(commit) => String::from_utf8(commit)?.trim().to_owned(),
            Err(_) if resolve(cli, revision).is_none() => return Ok(tree),
            Err(error) => return Err(error),
        };
        let mut left = paths;
        while !left.is_empty() {
            let mut bytes = 0;
            let fitting = left.iter().take_while(|path| {
                bytes += path.as_os_str().len() + 1;
                bytes <= MAX_PATH_BYTES
            });
            let (now, later) = left.split_at(fitting.count().max(1));
            left = later;
            let mut args: Vec<OsString> = parse::BLOBS.iter().map(OsString::from).collect();
            args.extend([OsString::from(&commit), "--".into()]);
            args.extend(now.iter().map(OsString::from));
            tree.blobs.extend(parse::blobs(&cli.git(&args)?));
        }
        tree.commit = Some(commit);
        Ok(tree)
    }

    /// Takes the path as Git wrote it, since on Windows `path` may have `\` in it, and Git then
    /// misses a `.gitattributes` in a subfolder.
    fn blob(&self, path: &Path) -> Option<Blob<'_>> {
        let (path, id) = self.blobs.get_key_value(path)?;
        Some(Blob { id, path })
    }

    fn origin(&self) -> FileOrigin {
        FileOrigin::Commit(self.commit.clone())
    }
}

/// A file's contents by the id Git keeps them under, and the path they're checked out at, which
/// decides how Git converts them.
#[derive(Clone, Copy)]
pub(crate) struct Blob<'a> {
    pub id: &'a str,
    pub path: &'a Path,
}

/// Each of `wanted` as checkout would write it, so its line endings match the worktree's.
pub(crate) fn blobs(cli: &Runner<'_>, wanted: &[Blob<'_>]) -> Vec<Result<Version>> {
    match read_batch(cli, wanted) {
        Ok(read) => read,
        // Git stops at the first it can't read, such as a damaged one, so halving what's left
        // finds it and reads the rest.
        Err(_) if wanted.len() > 1 => {
            let (first, second) = wanted.split_at(wanted.len() / 2);
            let mut read = blobs(cli, first);
            read.extend(blobs(cli, second));
            read
        }
        Err(error) => vec![Err(error)],
    }
}

/// [`blobs`] in one command, which fails when Git stops partway.
///
/// Git prints each blob's size before it, but that's the size before it converts line endings or
/// runs a filter, so it can't say where the blob ends. After each blob this asks for an object that
/// can't exist, and Git's answer that it's missing ends the blob. Its name is random, so no file
/// can hold that line.
fn read_batch(cli: &Runner<'_>, wanted: &[Blob<'_>]) -> Result<Vec<Result<Version>>> {
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["cat-file", "--batch", "--filters", "--buffer"];
    // Git before 2.38 has no `-z`, so only a path with a newline in it needs a newer one.
    let has_newline = |blob: &Blob| blob.path.as_os_str().as_encoded_bytes().contains(&b'\n');
    let separator = match wanted.iter().any(has_newline) {
        true => {
            args.push("-z");
            b'\0'
        }
        false => b'\n',
    };
    let nothing = format!("tarkka_{}", random_hex()?);
    let mut input = Vec::new();
    for Blob { id, path } in wanted {
        input.extend_from_slice(id.as_bytes());
        input.push(b' ');
        input.extend_from_slice(path.as_os_str().as_encoded_bytes());
        input.push(separator);
        input.extend_from_slice(nothing.as_bytes());
        input.push(separator);
    }
    let output = cli.git_with_input(&args, Some(&input))?;
    let end = format!("{nothing} missing\n");
    let mut lines = output.split_inclusive(|&byte| byte == b'\n');
    let read = wanted.iter().map(|blob| {
        let header = lines.next().context("Git printed fewer files than asked")?;
        let mut contents = Vec::new();
        for line in lines.by_ref().take_while(|line| *line != end.as_bytes()) {
            contents.extend_from_slice(line);
        }
        if header.ends_with(b" missing\n") {
            bail!("Git has no object {} for {}", blob.id, blob.path.display());
        }
        // Git ends each blob with a newline of its own.
        contents.pop();
        Ok(Version::from_bytes(contents))
    });
    Ok(read.collect())
}
