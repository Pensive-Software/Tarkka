//! The settings that keep Git from running what a restricted repository names. A folder
//! unpacked from an archive keeps whatever `.git/config` it was packed with.

use std::ffi::OsString;

use crate::parse::os_string;

/// Every setting, each after the scope of the file it came from.
pub(crate) const LIST: &[&str] = &["config", "--list", "--show-scope", "--null"];

/// Reads `LIST`: a key and value for each command the repository's own config gives `status`,
/// `diff`, `diff-index`, `ls-files` or `cat-file --filters`, that switches it off. The user's
/// global and system config are left alone, since the user wrote them.
pub(crate) fn overrides(listed: &[u8]) -> Vec<(OsString, &'static str)> {
    let mut overrides = Vec::new();
    let mut fields = listed.split(|&byte| byte == 0);
    while let (Some(scope), Some(setting)) = (fields.next(), fields.next()) {
        // A file the repository's config includes is listed with the repository's scope.
        if !matches!(scope, b"local" | b"worktree") {
            continue;
        }
        let (key, value) = match setting.iter().position(|&byte| byte == b'\n') {
            Some(newline) => (&setting[..newline], &setting[newline + 1..]),
            // A key with no value is true.
            None => (setting, &b"true"[..]),
        };
        if key == b"core.fsmonitor" {
            if !is_bool(value) {
                overrides.push((os_string(key), "false"));
            }
        } else if let Some(section) = filter_section(key)
            && !value.is_empty()
        {
            overrides.extend(switched_off(key, section));
        }
    }
    overrides
}

/// Reads `LIST`: a key and value for each filter any config names, the user's own too, that
/// switches it off.
pub(crate) fn without_filters(listed: &[u8]) -> Vec<(OsString, &'static str)> {
    let settings = listed.split(|&byte| byte == 0).skip(1).step_by(2);
    let keys = settings.filter_map(|setting| setting.split(|&byte| byte == b'\n').next());
    keys.filter_map(|key| Some((key, filter_section(key)?)))
        .flat_map(|(key, section)| switched_off(key, section))
        .collect()
}

/// What switches off the filter `section`, whose command is at `key`.
fn switched_off(key: &[u8], section: &[u8]) -> [(OsString, &'static str); 2] {
    [
        (os_string(key), ""),
        // Git fails a required filter that has no command.
        (os_string(&[section, b".required"].concat()), "false"),
    ]
}

fn filter_section(key: &[u8]) -> Option<&[u8]> {
    [&b".clean"[..], b".smudge", b".process"]
        .iter()
        .find_map(|command| key.strip_suffix(*command))
        .filter(|section| section.starts_with(b"filter."))
}

/// Whether Git reads `value` as a boolean. For `core.fsmonitor` that means Git's own daemon, or
/// none, rather than a command. Git reads a number as one only when it fits in an `int`.
fn is_bool(value: &[u8]) -> bool {
    let value = String::from_utf8_lossy(value).to_ascii_lowercase();
    matches!(
        value.as_str(),
        "" | "true" | "yes" | "on" | "false" | "no" | "off"
    ) || value.parse::<i32>().is_ok()
}

#[cfg(test)]
mod tests;
