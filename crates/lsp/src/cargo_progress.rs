//! How far along rust-analyzer's two long waits are, which it doesn't say: Cargo downloading
//! crates, and building the build scripts and proc macros.
//!
//! rust-analyzer passes on each line Cargo prints as it downloads, which counts down the crates
//! left once Cargo is told to show its progress. Of the build it only names each script it ran and
//! macro it built, so how many there will be is counted from the lockfile and the crates Cargo
//! downloaded for it. Cargo skips a few of those, so the build ends a little before its bar would.

use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock},
    thread,
};

use sandbox::folders::read_file_itself;

/// Makes Cargo show its progress with no terminal, for which it needs to be told a width.
pub(crate) const ENV: [(&str, &str); 2] = [
    ("CARGO_TERM_PROGRESS_WHEN", "always"),
    ("CARGO_TERM_PROGRESS_WIDTH", "80"),
];

/// What rust-analyzer calls each wait.
const DOWNLOAD: &str = "Fetching";
const BUILD: &str = "Building compile-time-deps";

pub(crate) struct CargoProgress {
    lockfile: PathBuf,
    cargo_home: PathBuf,
    /// The most crates that were left to download at once.
    most_left: usize,
    downloaded: Option<f32>,
    /// What the build says it has done. It names some twice, such as a script it runs for two
    /// versions of a crate.
    built: HashSet<String>,
    /// How many of those there will be, once they're counted.
    to_build: Arc<OnceLock<usize>>,
}

impl CargoProgress {
    /// For a workspace that `lockfile` locks, whose crates Cargo downloads into `cargo_home`.
    pub(crate) fn new(lockfile: PathBuf, cargo_home: PathBuf) -> Self {
        Self {
            lockfile,
            cargo_home,
            most_left: 0,
            downloaded: None,
            built: HashSet::new(),
            to_build: Arc::default(),
        }
    }

    /// The work called `title` began.
    pub(crate) fn began(&mut self, title: &str) {
        match title {
            DOWNLOAD => {
                self.most_left = 0;
                self.downloaded = None;
            }
            BUILD => {
                self.built.clear();
                self.to_build = Arc::default();
                let (lockfile, cargo_home) = (self.lockfile.clone(), self.cargo_home.clone());
                let counted = self.to_build.clone();
                // It reads a file for each crate, which the server's other messages needn't wait
                // for.
                thread::Builder::new()
                    .name("crates to build".into())
                    .spawn(move || counted.set(count(&lockfile, &cargo_home)))
                    .ok();
            }
            _ => {}
        }
    }

    /// How far along the work called `title` is, from 0 to 1, now that it says `message`, if that
    /// can be told.
    pub(crate) fn reported(&mut self, title: &str, message: &str) -> Option<f32> {
        match title {
            DOWNLOAD => {
                if let Some(left) = crates_left(message) {
                    // More are found as the first are downloaded.
                    if left > self.most_left {
                        self.most_left = left;
                        self.downloaded = Some(0.);
                    }
                    if self.most_left > 0 {
                        let now = 1. - left as f32 / self.most_left as f32;
                        // rust-analyzer can run Cargo twice at once, each with its own count.
                        self.downloaded = Some(self.downloaded.unwrap_or(0.).max(now));
                    }
                }
                self.downloaded
            }
            BUILD => {
                self.built.insert(message.to_owned());
                match self.to_build.get() {
                    None | Some(0) => None,
                    Some(all) => Some((self.built.len() as f32 / *all as f32).min(1.)),
                }
            }
            _ => None,
        }
    }
}

/// The crates left to download, from a line such as "Downloading 12 crates, remaining bytes:
/// 3.4MiB". Cargo draws over its progress, so a line can hold several, the latest last.
fn crates_left(message: &str) -> Option<usize> {
    let (_, latest) = message.rsplit_once("Downloading ")?;
    let (left, rest) = latest.split_once(' ')?;
    rest.starts_with("crate").then(|| left.parse().ok())?
}

/// How many build scripts and proc macros are in the crates `lockfile` names that Cargo has
/// downloaded into `cargo_home`, which are only those this platform needs.
///
/// A sandbox may change that folder, so it could lead this to a file of the user's, but all that
/// comes of what's read is a count.
fn count(lockfile: &Path, cargo_home: &Path) -> usize {
    let locked = table(lockfile);
    let packages = (locked.as_ref())
        .and_then(|table| table.get("package")?.as_array())
        .into_iter()
        .flatten();
    let registries: Vec<_> = (fs::read_dir(cargo_home.join("registry").join("src")).into_iter())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    packages
        .filter_map(|package| {
            let named = |key| package.get(key)?.as_str();
            let folder = format!("{}-{}", named("name")?, named("version")?);
            // A pull request writes its lockfile, so a name could be a path to elsewhere.
            let mut parts = Path::new(&folder).components();
            if !matches!(
                (parts.next(), parts.next()),
                (Some(Component::Normal(_)), None)
            ) {
                return None;
            }
            (registries.iter()).find_map(|registry| builds(&registry.join(&folder)))
        })
        .sum()
}

/// How many of a build script and a proc macro the crate in `folder` has, if it's there.
fn builds(folder: &Path) -> Option<usize> {
    let manifest = table(&folder.join("Cargo.toml"))?;
    let script = match manifest.get("package").and_then(|it| it.get("build")) {
        Some(toml::Value::Boolean(build)) => *build,
        Some(_) => true,
        None => folder.join("build.rs").exists(),
    };
    let lib = manifest.get("lib");
    let proc_macro = ["proc-macro", "proc_macro"]
        .iter()
        .any(|key| lib.and_then(|lib| lib.get(key)?.as_bool()) == Some(true));
    Some(usize::from(script) + usize::from(proc_macro))
}

fn table(path: &Path) -> Option<toml::Table> {
    String::from_utf8(read_file_itself(path)?)
        .ok()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests;
