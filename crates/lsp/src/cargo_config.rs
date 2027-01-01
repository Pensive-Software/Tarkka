//! The Cargo settings above a worktree, which Cargo reads wherever its home is.
//!
//! Cargo reads `.cargo/config.toml`, or the older `.cargo/config`, in the folder it runs in and
//! every folder above it, such as the user's own `~/.cargo/config.toml`. Those in the worktree a
//! sandbox may read already. One above it that a sandbox can see but not read stops Cargo, which
//! on Linux, where Landlock can't hide a file, it always can. So Tarkka reads each itself first:
//! one with nothing that may be a secret in it the sandbox may read too, so rust-analyzer builds
//! as the user's own builds do, and one with a secret it's kept from.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The names Cargo reads in a folder's `.cargo`.
const NAMES: [&str; 2] = ["config", "config.toml"];

/// How deep `include`s are followed, past which a file is taken to hold a secret.
const DEEPEST: usize = 8;

/// The words in a setting's name, or an environment variable's, that say it may be a secret.
const SECRET_WORDS: [&str; 5] = ["token", "credential", "password", "secret", "key"];

/// The Cargo settings above a worktree.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Above {
    /// Those with nothing that may be a secret in them, and what they include.
    pub(crate) readable: Vec<PathBuf>,
    /// Those that may hold a secret, which a sandbox is kept from.
    pub(crate) secret: Vec<Secret>,
}

/// A settings file that may hold a secret.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Secret {
    pub(crate) path: PathBuf,
    /// Why: the setting's name, such as `registries.mine.token`.
    pub(crate) why: String,
}

/// The settings Cargo reads in the folders above `worktree`, not those in it.
pub(crate) fn above(worktree: &Path) -> Above {
    let mut above = Above::default();
    for folder in worktree.ancestors().skip(1) {
        for name in NAMES {
            let path = folder.join(".cargo").join(name);
            if path.is_file() {
                check(&path, 0, &mut above);
            }
        }
    }
    above
}

/// Adds the file at `path`, and those it includes, to `above`, `depth` includes in.
fn check(path: &Path, depth: usize, above: &mut Above) {
    let mut secret = |why: String| {
        above.secret.push(Secret {
            path: path.to_path_buf(),
            why,
        });
    };
    if depth > DEEPEST {
        secret("it's included too many times over to check".into());
        return;
    }
    // One Tarkka can't read or understand, Cargo couldn't either, but might in a way Tarkka
    // doesn't know of.
    let Ok(text) = fs::read_to_string(path) else {
        secret("Tarkka couldn't read it to check".into());
        return;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        secret("Tarkka couldn't understand it to check".into());
        return;
    };
    if let Some(why) = secret_in_table(&table, "") {
        secret(why);
        return;
    }
    above.readable.push(path.to_path_buf());
    let folder = path.parent().unwrap_or(Path::new(""));
    for included in includes(&table) {
        check(&folder.join(included), depth + 1, above);
    }
}

/// The files `table` includes, as `include = "a.toml"`, a list of them, or a list of tables
/// with a `path` each.
fn includes(table: &toml::Table) -> Vec<PathBuf> {
    let path = |value: &toml::Value| match value {
        toml::Value::String(path) => Some(PathBuf::from(path)),
        toml::Value::Table(table) => table.get("path")?.as_str().map(PathBuf::from),
        _ => None,
    };
    match table.get("include") {
        Some(toml::Value::Array(values)) => values.iter().filter_map(path).collect(),
        Some(value) => path(value).into_iter().collect(),
        None => Vec::new(),
    }
}

/// The name of the first setting in `value`, at `at`, that may be a secret: one whose name, or
/// an environment variable's in `[env]`, says it may be, or a URL with a password in it.
fn secret_in(value: &toml::Value, at: &str) -> Option<String> {
    match value {
        toml::Value::Table(table) => secret_in_table(table, at),
        toml::Value::Array(values) => values.iter().find_map(|value| secret_in(value, at)),
        toml::Value::String(text) => has_password(text).then(|| at.to_owned()),
        _ => None,
    }
}

/// [`secret_in`] for a table.
fn secret_in_table(table: &toml::Table, at: &str) -> Option<String> {
    table.iter().find_map(|(key, value)| {
        let at = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        let named = key.to_lowercase();
        if SECRET_WORDS.iter().any(|word| named.contains(word)) {
            return Some(at);
        }
        secret_in(value, &at)
    })
}

/// Whether `text` is a URL with a user's password in it, such as a proxy's.
fn has_password(text: &str) -> bool {
    let Some((_, rest)) = text.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority
        .rsplit_once('@')
        .is_some_and(|(user, _)| user.contains(':'))
}

#[cfg(test)]
mod tests;
