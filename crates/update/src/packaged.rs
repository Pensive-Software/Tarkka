//! A Tarkka from the `.deb` or `.rpm`. Only the package manager can replace its files, so this finds
//! updates and names the page to download them from.

use std::{env, fmt, fs, path::Path};

use anyhow::{Result, bail};
use model::{Update, UpdateBackend};
use semver::Version;
use velopack::{bundle::Manifest, sources::UpdateSource};

use crate::server::{SERVER, Server, newer_than};

/// The file only these packages have, from the folder Tarkka is in. `script/package` writes the
/// channel and the version there.
const RELEASE: &str = "../share/tarkka/release";

pub struct Packaged {
    server: Box<dyn UpdateSource>,
    channel: String,
    running: Version,
}

impl fmt::Debug for Packaged {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Packaged").finish_non_exhaustive()
    }
}

impl Packaged {
    /// The Tarkka running, unless it isn't from one of these packages.
    pub fn find() -> Option<Self> {
        let tarkka = env::current_exe().ok()?;
        Self::within(tarkka.parent()?, Box::new(Server::new(SERVER)))
    }

    /// The one in `folder`.
    fn within(folder: &Path, server: Box<dyn UpdateSource>) -> Option<Self> {
        let release = fs::read_to_string(folder.join(RELEASE)).ok()?;
        let (channel, version) = release.trim().split_once(' ')?;
        Some(Self {
            server,
            channel: channel.into(),
            running: Version::parse(version).ok()?,
        })
    }
}

impl UpdateBackend for Packaged {
    fn check(&self) -> Result<Option<Update>> {
        let tarkka = Manifest {
            version: self.running.clone(),
            ..Manifest::default()
        };
        let feed = self.server.get_release_feed(&self.channel, &tarkka, "")?;
        let releases = newer_than(&self.running, feed);
        Ok(releases.first().cloned().map(|newest| Update {
            version: newest.version,
            releases,
            page: Some(format!("{SERVER}/download")),
        }))
    }

    fn download(&self, _: &str, _: &(dyn Fn(f32) + Sync)) -> Result<()> {
        bail!("The package manager updates this Tarkka")
    }

    fn closes_another(&self) -> Result<bool> {
        Ok(false)
    }

    fn install_on_exit(&self, _: &str) -> Result<()> {
        bail!("The package manager updates this Tarkka")
    }
}

#[cfg(test)]
mod tests;
