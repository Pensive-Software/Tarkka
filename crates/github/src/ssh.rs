//! Asks `ssh` which server a host leads to. Someone with two accounts often gives one a host of its
//! own in their SSH config, such as `github.com-work`, and clones from that.

use crate::programs::{Programs, command};

#[derive(Debug)]
pub(crate) struct Ssh {
    programs: Programs,
}

impl Ssh {
    pub(crate) fn new(programs: Programs) -> Self {
        Self { programs }
    }

    /// The server that Git connects to for `host`, or `None` when `ssh` can't say. It only reads
    /// their SSH config, without connecting to anything. A `Match exec` line there runs its command,
    /// as it does whenever Git uses `ssh`.
    pub(crate) fn server(&self, host: &str) -> Option<String> {
        if !is_plain(host) {
            return None;
        }
        let output = command(&self.programs.find("ssh")?)
            .arg("-G")
            // Looks names up online when their config turns it on.
            .args(["-o", "CanonicalizeHostname=no"])
            // Who Git connects to GitHub as, which a `Match user` line can ask for.
            .args(["-l", "git"])
            .args(["--", host])
            .output()
            .ok()?;
        let config = String::from_utf8_lossy(&output.stdout);
        let server = config.lines().find_map(|it| it.strip_prefix("hostname "))?;
        Some(server.trim().to_lowercase())
    }
}

/// `host` comes from a repository, which could be anyone's. This keeps it from being an option of
/// `ssh`, and from being more than a name in a command of theirs that `Match exec` puts it in.
fn is_plain(host: &str) -> bool {
    let plain = |it: char| it.is_ascii_alphanumeric() || matches!(it, '.' | '-' | '_');
    host.starts_with(|first: char| first.is_ascii_alphanumeric()) && host.chars().all(plain)
}

#[cfg(all(test, unix))]
mod tests;
