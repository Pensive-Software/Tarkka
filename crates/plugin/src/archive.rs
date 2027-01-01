//! A plugin's zip, which has its `plugin.toml` at the root beside everything else it ships, or
//! another zip Tarkka downloads.
//!
//! Anyone could have made the zip, so nothing in it lands outside the folder it's unpacked in:
//! only plain files and folders, by names that mean the same on every system.

use std::{
    collections::HashMap,
    fs::{self, File},
    path::Path,
};

use anyhow::{Context as _, Result, bail};

use crate::install::copy_limited;

/// The largest zip.
pub(crate) const MAX_ZIP: u64 = 256 << 20;
/// The most its files hold together.
const MAX_UNPACKED: u64 = 512 << 20;
const MAX_ENTRIES: usize = 10_000;

/// Unpacks the zip at `archive` into `destination`, an empty folder.
pub(crate) fn unpack(archive: &Path, destination: &Path) -> Result<()> {
    unpack_limited(archive, destination, MAX_UNPACKED)
}

fn unpack_limited(archive: &Path, destination: &Path, limit: u64) -> Result<()> {
    let file = File::open(archive)?;
    if file.metadata()?.len() > MAX_ZIP {
        bail!("it's over {} MiB", MAX_ZIP >> 20);
    }
    let mut zip = zip::ZipArchive::new(file).context("it isn't a zip Tarkka can read")?;
    if zip.len() > MAX_ENTRIES {
        bail!("it has over {MAX_ENTRIES} files");
    }
    // Each path in it, and the folders on the way, by what a system that ignores case calls it.
    let mut names: HashMap<String, String> = HashMap::new();
    let mut left = limit;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let name = entry.name()?.into_owned();
        let path = name.strip_suffix('/').unwrap_or(&name);
        if let Some(problem) = path.split('/').find_map(problem_with) {
            bail!("it has a file called {name:?}, and {problem}");
        }
        // Windows and macOS would take them for one.
        let ends = path.match_indices('/').map(|(at, _)| at);
        for part in ends.chain([path.len()]).map(|end| &path[..end]) {
            let known = names.entry(part.to_lowercase()).or_insert(part.into());
            if known != part {
                bail!("{known:?} and {part:?} in it differ only by case");
            }
        }
        // What a link or a device says it is, on the systems that have them.
        let kind = entry.unix_mode().map_or(0, |mode| mode & 0o170_000);
        if !matches!(kind, 0 | 0o100_000 | 0o040_000) {
            bail!("{name:?} in it is a link or a special file");
        }
        let output = path
            .split('/')
            .fold(destination.to_path_buf(), |folder, part| folder.join(part));
        if entry.is_dir() {
            fs::create_dir_all(&output)?;
            continue;
        }
        if let Some(folder) = output.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = File::create_new(&output)
            .with_context(|| format!("Couldn't write {}", output.display()))?;
        left -= copy_limited(&mut entry, &mut file, left)
            .with_context(|| format!("Couldn't unpack {name:?}"))?;
    }
    Ok(())
}

/// Why `part` of a path can't be a file's name on every system, if it can't.
pub(crate) fn problem_with(part: &str) -> Option<&'static str> {
    if part.is_empty() || part == "." || part == ".." {
        return Some("its path isn't a plain one");
    }
    let is_refused = |c: char| c.is_control() || r#"\:<>"|?*"#.contains(c);
    if part.contains(is_refused) || part.ends_with(['.', ' ']) {
        return Some("Windows has no such names");
    }
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_ascii_uppercase();
    let is_port = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    };
    let is_device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    );
    (is_device || is_port("COM") || is_port("LPT"))
        .then_some("Windows keeps that name for a device")
}

#[cfg(test)]
mod tests;
