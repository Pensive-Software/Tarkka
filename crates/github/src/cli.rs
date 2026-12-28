//! Asks `gh`, GitHub's own command line tool, for the token it signed in with.

use std::path::Path;

use anyhow::{Context as _, Result};
use model::{ForgeCli, ForgeProblem};

use crate::programs::{Programs, command};

/// The first version that can give its token.
const OLDEST: &str = "2.17";

#[derive(Debug)]
pub(crate) struct Cli {
    programs: Programs,
}

impl Cli {
    pub(crate) fn new(programs: Programs) -> Self {
        Self { programs }
    }

    /// Looks for `gh` and asks it again each time, so installing it, updating it or signing in is
    /// enough for the next read to work.
    pub(crate) fn token(&self) -> Result<String> {
        let Some(gh) = self.programs.find("gh") else {
            let cli = ForgeCli::Missing {
                install: self.install_command(),
            };
            return Err(ForgeProblem::NoToken { cli }.into());
        };
        let output = command(&gh)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .args(["auth", "token", "--hostname", "github.com"])
            .output()
            .context("couldn't start `gh`")?;
        let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if output.status.success() && !token.is_empty() {
            return Ok(token);
        }
        // Without this, signing in would seem to change nothing. Ubuntu 22.04 installs such a `gh`.
        let outdated = String::from_utf8_lossy(&output.stderr).contains("unknown command");
        let cli = match outdated {
            true => ForgeCli::Outdated {
                needs: OLDEST,
                update: update_command(&gh),
            },
            false => ForgeCli::Installed,
        };
        Err(ForgeProblem::NoToken { cli }.into())
    }

    fn install_command(&self) -> Option<&'static str> {
        if cfg!(windows) {
            Some("winget install GitHub.cli")
        } else if cfg!(target_os = "macos") && self.programs.find("brew").is_some() {
            Some("brew install gh")
        } else {
            None
        }
    }
}

/// Only what installed `gh` can update it, and the folder it's in says what that was.
fn update_command(gh: &Path) -> Option<&'static str> {
    // Homebrew links to it from a folder that other installers use too.
    let gh = gh.canonicalize().ok()?;
    let is_in = |name| gh.ancestors().any(|folder| folder.ends_with(name));
    if is_in("Cellar/gh") {
        Some("brew upgrade gh")
    } else if is_in("GitHub CLI") {
        Some("winget upgrade GitHub.cli")
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
