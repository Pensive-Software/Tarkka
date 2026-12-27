//! Pensive's update server, which serves the files `vpk` packs: a list of releases for each kind of
//! computer, and the packages it names.
//!
//! Velopack checks each package against the hash in that list, but nothing checks the list itself
//! yet beyond HTTPS. Whoever controls the server can have Tarkka install anything, so the list has
//! to be signed, and the signature checked here, before the first release.

use std::{path::Path, sync::mpsc};

use model::Release;
use semver::Version;
use velopack::{
    Error, HttpOptions, VelopackAsset, VelopackAssetFeed,
    bundle::Manifest,
    sources::{HttpSource, UpdateSource},
};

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

/// [`HttpSource`] with a time limit for each kind of request.
pub struct Server {
    releases: HttpSource,
    packages: HttpSource,
}

impl Server {
    pub fn new(url: &str) -> Self {
        let within = |milliseconds| {
            let options = HttpOptions {
                TimeoutMilliseconds: milliseconds,
                ..HttpOptions::default()
            };
            HttpSource::new_with_options(url, options)
        };
        Self {
            releases: within(ANSWER_MS),
            packages: within(PACKAGE_MS),
        }
    }
}

impl UpdateSource for Server {
    fn get_release_feed(
        &self,
        channel: &str,
        app: &Manifest,
        staged_user_id: &str,
    ) -> Result<VelopackAssetFeed, Error> {
        (self.releases).get_release_feed(channel, app, staged_user_id)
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
