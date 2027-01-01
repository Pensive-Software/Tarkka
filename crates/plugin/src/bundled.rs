//! The plugins that come with Tarkka. They aren't in the installer: Tarkka downloads each from its
//! update server the first time it runs.
//!
//! `bundled.json` pins each one by its hash, so what's downloaded is what this Tarkka was built
//! for whatever the server sends, and there's no list to sign. A Tarkka that pins another version
//! downloads that one as it starts, which is how they update. The update server's `updates.js
//! plugin` uploads a plugin's zip and prints its pin. It has to be uploaded before a Tarkka that
//! pins it is out.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

use crate::{
    Plugin,
    archive::{self, MAX_ZIP},
    cache, check_whole, install,
    install::{Held, copy_limited, named_by_hash, once_held},
    is_whole,
    manifest::check_id,
};

/// How long connecting to the server can take, and then the whole download.
const CONNECT: Duration = Duration::from_secs(15);
const DOWNLOAD: Duration = Duration::from_secs(20 * 60);
/// How long to wait for another Tarkka that's downloading the same plugin.
const OTHERS_DOWNLOAD: Duration = Duration::from_secs(21 * 60);

/// One version of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    /// Its manifest's ID, and what Settings shows until it's downloaded.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// Of its zip, in lowercase hex.
    pub sha256: String,
    /// Its zip's, in bytes.
    pub size: u64,
}

/// The plugins that come with this Tarkka.
pub fn pins() -> Result<Vec<Pin>> {
    parse(include_str!("bundled.json")).context("bundled.json is wrong")
}

fn parse(json: &str) -> Result<Vec<Pin>> {
    let pins: Vec<Pin> = serde_json::from_str(json)?;
    let mut ids = BTreeSet::new();
    for pin in &pins {
        check_id("id", &pin.id)?;
        if !ids.insert(&pin.id) {
            bail!("{} is pinned twice", pin.id);
        }
        let is_hex = |c: u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        if pin.sha256.len() != 64 || !pin.sha256.bytes().all(is_hex) {
            bail!("{}'s hash isn't a SHA-256 in lowercase hex", pin.id);
        }
        if pin.size == 0 || pin.size > MAX_ZIP {
            bail!("{} is {} bytes, which can't be right", pin.id, pin.size);
        }
    }
    Ok(pins)
}

impl Pin {
    fn versions(&self, cache: &Path) -> PathBuf {
        cache::bundled(cache).join(&self.id)
    }

    fn folder(&self, cache: &Path) -> PathBuf {
        named_by_hash(&self.versions(cache), &self.sha256)
    }

    /// Whether a server called `server` can only be this plugin's: its servers are called what it
    /// is, or that and a dash and more. So no other plugin can take one's place, even before this
    /// one is downloaded.
    pub fn owns_server(&self, server: &str) -> bool {
        (server.strip_prefix(&self.id)).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    }

    /// The plugin, if this version of it was downloaded into `cache` before and is all still there.
    pub fn installed(&self, cache: &Path) -> Result<Option<Plugin>> {
        if !is_whole(&self.folder(cache)) {
            return Ok(None);
        }
        match install::hold(&self.folder(cache), &self.sha256)? {
            Some(held) => self.load(cache, held).map(Some),
            None => Ok(None),
        }
    }

    /// Downloads it from `server` into `cache`, unless it's there.
    pub fn install(&self, cache: &Path, server: &str) -> Result<Plugin> {
        let folder = self.folder(cache);
        let url = format!(
            "{}/plugins/{}/{}.zip",
            server.trim_end_matches('/'),
            self.id,
            self.sha256
        );
        let fill = |whole: &Path, work: &Path| {
            let zip = work.join("download");
            self.download(&url, &zip)
                .with_context(|| format!("Couldn't download {url}"))?;
            archive::unpack(&zip, whole)?;
            check_whole(whole)
        };
        let held = once_held(OTHERS_DOWNLOAD, &folder, &self.sha256, is_whole, fill)?;
        self.load(cache, held)
    }

    fn load(&self, cache: &Path, held: Held) -> Result<Plugin> {
        let mut plugin = Plugin::load(&self.folder(cache))?;
        let found = &plugin.manifest.id;
        if *found != self.id {
            bail!("it's called {found}, rather than {}", self.id);
        }
        if let Some(server) =
            (plugin.manifest.language_servers.iter()).find(|server| !self.owns_server(&server.id))
        {
            bail!(
                "its server {} isn't called {}, or that and a dash and more",
                server.id,
                self.id
            );
        }
        plugin.held(self.sha256.clone(), held);
        plugin.bundled = true;
        Ok(plugin)
    }

    fn download(&self, url: &str, destination: &Path) -> Result<()> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Only a server chosen when Tarkka was built, to try plugins out, isn't HTTPS.
            .https_only(url.starts_with("https:"))
            .timeout_connect(Some(CONNECT))
            .timeout_global(Some(DOWNLOAD))
            .build()
            .into();
        let mut response = agent.get(url).call()?;
        let mut file = File::create(destination)?;
        let size = copy_limited(response.body_mut().as_reader(), &mut file, self.size)?;
        drop(file);
        if size != self.size || install::sha256(destination)? != self.sha256 {
            bail!("it isn't the one this Tarkka was built for");
        }
        Ok(())
    }
}

/// Removes every version in `cache` that `pins` doesn't have and no Tarkka is using, and what's
/// left of downloads that were cut short.
pub fn prune(cache: &Path, pins: &[Pin]) {
    let wanted: Vec<_> = pins.iter().map(|pin| pin.folder(cache)).collect();
    for plugin in fs::read_dir(cache::bundled(cache))
        .into_iter()
        .flatten()
        .flatten()
    {
        install::prune(&plugin.path(), &wanted);
    }
}

#[cfg(test)]
mod tests;
