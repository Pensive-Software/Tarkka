//! Pensive's update server, which has one list of the releases for every kind of computer, and the
//! packages it names.
//!
//! The server isn't trusted. [`signed`] checks who signed the list, and Velopack checks each package
//! against the hash in it.

use std::{path::Path, sync::mpsc};

use model::Release;
use semver::Version;
use velopack::{
    Error, HttpOptions, VelopackAsset, VelopackAssetFeed,
    bundle::Manifest,
    download::download_url_as_string,
    sources::{HttpSource, UpdateSource},
};

use crate::signed;

/// Where the releases are. `TARKKA_UPDATE_SERVER` names another when Tarkka is built, to try an
/// update out. It isn't read as Tarkka runs, so nothing on the computer can redirect an installed
/// one.
pub const SERVER: &str = match option_env!("TARKKA_UPDATE_SERVER") {
    Some(server) => server,
    None => "https://updates.pensivecode.com",
};

/// How long the server has to answer with its releases, and then to send a package, before Tarkka
/// gives up. Velopack would wait forever.
const ANSWER_MS: u64 = 30_000;
const PACKAGE_MS: u64 = 60 * 60 * 1000;

/// The releases in `feed` newer than `running`, the newest first.
pub fn newer_than(running: &Version, feed: VelopackAssetFeed) -> Vec<Release> {
    let packages = feed.Assets.into_iter();
    let whole = packages.filter(|package| package.Type.eq_ignore_ascii_case("Full"));
    let mut newer: Vec<_> = whole
        .filter_map(|package| Some((Version::parse(&package.Version).ok()?, package)))
        .filter(|(version, _)| version > running)
        .collect();
    newer.sort_by(|(a, _), (b, _)| b.cmp(a));
    let releases = newer.into_iter().map(|(_, package)| Release {
        version: package.Version,
        notes: package.NotesMarkdown,
    });
    releases.collect()
}

/// The server at a URL, with a time limit for each kind of request.
pub struct Server {
    list: String,
    /// Who can sign the list, as [`signed::KEYS`] has them.
    keys: &'static str,
    packages: HttpSource,
}

impl Server {
    /// The one that installed copies of Tarkka update from.
    pub fn pensive() -> Self {
        Self::new(SERVER, signed::KEYS)
    }

    fn new(url: &str, keys: &'static str) -> Self {
        Self {
            list: format!("{}/releases.json", url.trim_end_matches('/')),
            keys,
            packages: HttpSource::new_with_options(url, within(PACKAGE_MS)),
        }
    }
}

fn within(milliseconds: u64) -> HttpOptions {
    HttpOptions {
        TimeoutMilliseconds: milliseconds,
        ..HttpOptions::default()
    }
}

impl UpdateSource for Server {
    fn get_release_feed(
        &self,
        channel: &str,
        _: &Manifest,
        _: &str,
    ) -> Result<VelopackAssetFeed, Error> {
        let list = download_url_as_string(&self.list, Some(&within(ANSWER_MS)))?;
        signed::releases(&list, channel, self.keys)
            .map_err(|error| Error::Other(format!("{error:#}")))
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<mpsc::Sender<i16>>,
    ) -> Result<(), Error> {
        (self.packages).download_release_entry(asset, local_file, progress)
    }
}

#[cfg(test)]
mod tests;
