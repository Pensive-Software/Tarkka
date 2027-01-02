//! Pensive's update server, which has one list of the releases for every kind of computer, and the
//! packages it names.
//!
//! The server isn't trusted. [`signed`] checks who signed the list, and Velopack checks each package
//! against the hash in it. Nothing checks what people download from the server's `/download` page,
//! which is also how the `.deb` and `.rpm` update.

use std::{
    fs::File,
    io::{Read as _, Write as _},
    path::Path,
    sync::mpsc,
    time::Duration,
};

use model::Release;
use semver::Version;
use ureq::{Agent, Body, config::Config};
use velopack::{Error, VelopackAsset, VelopackAssetFeed, bundle::Manifest, sources::UpdateSource};

use crate::signed;

/// Where the releases are. `TARKKA_UPDATE_SERVER` names another when Tarkka is built, to try an
/// update out. It isn't read as Tarkka runs, so nothing on the computer can redirect an installed
/// one.
pub const SERVER: &str = match option_env!("TARKKA_UPDATE_SERVER") {
    Some(server) => server,
    None => "https://updates.pensivecode.com",
};

/// How long the server has to answer with its releases, and then to send a package, before Tarkka
/// gives up.
const ANSWER: Duration = Duration::from_secs(30);
const PACKAGE: Duration = Duration::from_secs(60 * 60);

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

/// The server at a URL. It takes the place of Velopack's `HttpSource`, which would save whatever the
/// server sends, however long, before it checks the size.
pub struct Server {
    url: &'static str,
    /// Who can sign the list, as [`signed::KEYS`] has them.
    keys: &'static str,
}

impl Server {
    /// The one that installed copies of Tarkka update from.
    pub fn pensive() -> Self {
        Self {
            url: SERVER,
            keys: signed::KEYS,
        }
    }

    fn get(&self, file: &str, config: Config) -> Result<Body, Error> {
        let url = format!("{}/{file}", self.url.trim_end_matches('/'));
        match Agent::new_with_config(config).get(url).call() {
            Ok(answer) => Ok(answer.into_body()),
            // These quote the server, which could say anything.
            Err(ureq::Error::BadUri(_) | ureq::Error::Http(_) | ureq::Error::Protocol(_)) => Err(
                Error::Other("The update server's answer makes no sense".into()),
            ),
            Err(error) => Err(error.into()),
        }
    }
}

impl UpdateSource for Server {
    fn get_release_feed(
        &self,
        channel: &str,
        running: &Manifest,
        _: &str,
    ) -> Result<VelopackAssetFeed, Error> {
        let config = Agent::config_builder()
            .timeout_global(Some(ANSWER))
            .user_agent(format!("Tarkka/{}", running.version));
        // `ureq` stops at 10 MB.
        let list = self
            .get("releases.json", config.build())?
            .read_to_string()?;
        signed::releases(&list, channel, self.keys)
            .map_err(|error| Error::Other(format!("{error:#}")))
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress: Option<mpsc::Sender<i16>>,
    ) -> Result<(), Error> {
        let config = Agent::config_builder().timeout_global(Some(PACKAGE));
        let mut package = self.get(&asset.FileName, config.build())?.into_reader();
        let mut file = File::create(local_file)?;
        let mut chunk = vec![0; 1 << 20];
        let mut saved = 0;
        loop {
            let read = package.read(&mut chunk)?;
            if read == 0 {
                return Ok(());
            }
            saved += read as u64;
            if saved > asset.Size {
                let name = local_file.to_path_buf();
                return Err(Error::SizeInvalid(name, asset.Size, saved));
            }
            file.write_all(&chunk[..read])?;
            if let Some(progress) = &progress {
                // It's only for show, so it doesn't matter if nobody listens.
                let _ = progress.send((saved * 100 / asset.Size) as i16);
            }
        }
    }
}

#[cfg(test)]
mod tests;
