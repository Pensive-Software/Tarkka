//! Finds the folders of each [`FolderKind`] on this machine, which a plugin's servers read when its
//! manifest asks for them.
//!
//! Tarkka finds them itself, rather than take a path from the plugin, and lends them read-only.
//! A folder that holds the user's home, or holds or is in one of the folders where credentials are
//! kept, is never lent, whatever finding it turned up.

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use crate::{FolderKind, build};

/// A folder lent to a plugin, and the name it has under the plugin's folder for its kind, when
/// the kind has many, as the JDKs do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub name: Option<String>,
    pub path: PathBuf,
}

/// Folders in the user's home where credentials are kept, which nothing is lent from.
const SECRET: &[&str] = &[
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    ".docker",
    ".azure",
    ".config/gcloud",
];

/// Folders in the user's home whose settings may hold credentials, each with the folders in it that
/// hold none, which may be lent.
const SECRET_BUT: &[(&str, &[&str])] = &[
    (".m2", &["repository", "wrapper"]),
    (".gradle", &["caches", "jdks", "wrapper"]),
];

/// Where to look: the user's home, and what the environment says.
#[derive(Clone, Debug, Default)]
pub(crate) struct Places {
    pub home: Option<PathBuf>,
    /// `JAVA_HOME`.
    pub java_home: Option<PathBuf>,
    /// `MAVEN_HOME` and `M2_HOME`.
    pub maven_homes: Vec<PathBuf>,
    /// `GRADLE_USER_HOME`.
    pub gradle_home: Option<PathBuf>,
    /// The folders on `PATH`.
    pub path: Vec<PathBuf>,
    /// Folders outside the home that JDKs are installed in, such as `/usr/lib/jvm`.
    pub jdk_folders: Vec<PathBuf>,
}

impl Places {
    /// This machine's.
    pub fn from_env() -> Self {
        let mut jdk_folders = Vec::new();
        if cfg!(windows) {
            for program_files in ["ProgramFiles", "ProgramW6432"]
                .into_iter()
                .filter_map(from_env)
            {
                for vendor in [
                    "Java",
                    "Eclipse Adoptium",
                    "Microsoft",
                    "Zulu",
                    "Amazon Corretto",
                    "BellSoft",
                    "Semeru",
                ] {
                    jdk_folders.push(program_files.join(vendor));
                }
            }
        } else {
            jdk_folders.push("/usr/lib/jvm".into());
            jdk_folders.push("/Library/Java/JavaVirtualMachines".into());
        }
        Self {
            home: env::home_dir(),
            java_home: from_env("JAVA_HOME"),
            maven_homes: (["MAVEN_HOME", "M2_HOME"].into_iter())
                .filter_map(from_env)
                .collect(),
            gradle_home: from_env("GRADLE_USER_HOME"),
            path: env::var_os("PATH")
                .map(|path| env::split_paths(&path).collect())
                .unwrap_or_default(),
            jdk_folders,
        }
    }

    /// The folders of `kind` here that may be lent.
    pub fn find(&self, kind: FolderKind) -> Vec<Found> {
        let home = self.home.as_deref();
        let found = match kind {
            FolderKind::Jdks => self.jdks(),
            FolderKind::MavenRepository => home
                .iter()
                .map(|home| home.join(".m2").join("repository"))
                .map(|path| Found { name: None, path })
                .collect(),
            FolderKind::GradleCaches => (self.gradle_home.clone())
                .or_else(|| home.map(|home| home.join(".gradle")))
                .map(|gradle| gradle.join("caches").join("modules-2"))
                .map(|path| Found { name: None, path })
                .into_iter()
                .collect(),
        };
        found
            .into_iter()
            .filter(|found| found.path.is_dir() && !refused(&found.path, home))
            .collect()
    }

    /// Where each Maven installed is: those the environment names, the one `mvn` on `PATH` belongs
    /// to, following links, SDKMAN's and Scoop's, and those the user's own Maven wrappers
    /// downloaded.
    pub fn mavens(&self) -> Vec<PathBuf> {
        let mut homes = self.maven_homes.clone();
        for mvn in (self.path.iter())
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join(if cfg!(windows) { "mvn.cmd" } else { "mvn" }))
            .filter(|mvn| mvn.is_file())
        {
            if let Some(home) = (mvn.canonicalize().ok())
                .and_then(|mvn| Some(mvn.parent()?.parent()?.to_path_buf()))
            {
                // Homebrew's `mvn` is a script beside the folder that has Maven.
                homes.push(home.join("libexec"));
                homes.push(home);
            }
        }
        if let Some(home) = &self.home {
            homes.push(home.join(".sdkman/candidates/maven/current"));
            homes.push(home.join("scoop/apps/maven/current"));
            let folders = |folder: &Path| -> Vec<PathBuf> {
                let entries = fs::read_dir(folder).into_iter().flatten().flatten();
                let mut folders: Vec<_> = entries.map(|entry| entry.path()).collect();
                folders.sort();
                folders
            };
            // In a folder for the archive, then one for its URL, and then its own in older ones.
            for archive in folders(&home.join(".m2/wrapper/dists")) {
                for one in folders(&archive) {
                    homes.extend(folders(&one));
                    homes.push(one);
                }
            }
        }
        homes.retain(|home| build::maven_version(home).is_some());
        homes
    }

    /// Every JDK installed where JDKs usually are, each once, named by its folder.
    fn jdks(&self) -> Vec<Found> {
        let mut homes: Vec<PathBuf> = self.java_home.iter().cloned().collect();
        homes.extend(self.java_on_path());
        let mut parents: Vec<PathBuf> = Vec::new();
        if let Some(home) = &self.home {
            // IntelliJ's downloads, and SDKMAN's.
            parents.push(home.join(".jdks"));
            parents.push(home.join(".sdkman").join("candidates").join("java"));
            parents.push(
                home.join("Library")
                    .join("Java")
                    .join("JavaVirtualMachines"),
            );
        }
        parents.extend(self.jdk_folders.iter().cloned());
        for parent in parents {
            let Ok(entries) = fs::read_dir(&parent) else {
                continue;
            };
            let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            folders.sort();
            for folder in folders {
                // A macOS bundle keeps its JDK in `Contents/Home`.
                let bundled = folder.join("Contents").join("Home");
                homes.push(if bundled.is_dir() { bundled } else { folder });
            }
        }
        let mut seen = HashSet::new();
        let mut names = HashSet::new();
        let mut found = Vec::new();
        for path in homes {
            if !is_jdk(&path) {
                continue;
            }
            let Ok(real) = path.canonicalize() else {
                continue;
            };
            if !seen.insert(real) {
                continue;
            }
            let name = jdk_name(&path);
            let mut unique = name.clone();
            let mut next = 2;
            while !names.insert(unique.clone()) {
                unique = format!("{name}-{next}");
                next += 1;
            }
            found.push(Found {
                name: Some(unique),
                path,
            });
        }
        found
    }

    /// The JDK that the `java` on `PATH` belongs to, following links, as `/usr/bin/java` is one.
    fn java_on_path(&self) -> Option<PathBuf> {
        let java = (self.path.iter())
            .map(|folder| folder.join(JAVA))
            .find(|java| java.is_file())?;
        let real = java.canonicalize().ok()?;
        Some(real.parent()?.parent()?.to_path_buf())
    }
}

/// Whether `path` mustn't be lent: it holds the user's home, or holds or is in a folder of
/// credentials.
pub(crate) fn refused(path: &Path, home: Option<&Path>) -> bool {
    // Any of them can be a link, as those a dotfiles repository keeps are.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let path = real(path);
    let Some(home) = home.map(real) else {
        return false;
    };
    let holds_or_is_in = |secret: &str| {
        let secret = home.join(secret);
        let found = real(&secret);
        path.starts_with(&found) || (secret.exists() && found.starts_with(&path))
    };
    home.starts_with(&path)
        || SECRET.iter().any(|secret| holds_or_is_in(secret))
        || SECRET_BUT.iter().any(|(secret, but)| {
            let lent = |folder: &&str| path.starts_with(real(&home.join(secret).join(folder)));
            holds_or_is_in(secret) && !but.iter().any(lent)
        })
}

/// An absolute path an environment variable names.
fn from_env(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The program a JDK runs Java with.
const JAVA: &str = if cfg!(windows) { "java.exe" } else { "java" };

/// Whether `path` holds a JDK: its `release` file, and `java` in its `bin`.
fn is_jdk(path: &Path) -> bool {
    path.join("release").is_file() && path.join("bin").join(JAVA).is_file()
}

/// A JDK's name: its folder's, or its bundle's on macOS.
fn jdk_name(path: &Path) -> String {
    path.ancestors()
        .filter_map(Path::file_name)
        .map(|name| name.to_string_lossy())
        .find(|name| name != "Home" && name != "Contents")
        .map_or_else(|| "jdk".to_owned(), |name| name.into_owned())
}

#[cfg(test)]
mod tests;
