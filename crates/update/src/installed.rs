//! Updates an installed Tarkka from Pensive's update server, which serves the files `vpk` packs:
//! a list of releases for each kind of computer, and the packages it names.
//!
//! Velopack checks each package against the hash in that list, but nothing checks the list itself
//! yet beyond HTTPS. Whoever controls the server can have Tarkka install anything, so the list has
//! to be signed, and the signature checked here, before the first release.

use std::{
    collections::HashMap,
    fmt,
    fs::{self, File, TryLockError},
    io,
    path::Path,
    sync::{Mutex, mpsc},
    thread,
};

use anyhow::{Context as _, Result};
use model::{Release, Update, UpdateBackend};
use semver::Version;
use velopack::{
    Error, HttpOptions, UpdateCheck, UpdateInfo, UpdateManager, VelopackAsset, VelopackAssetFeed,
    bundle::Manifest,
    locator::{LocationContext, auto_locate_app_manifest},
    sources::{HttpSource, UpdateSource},
};

/// Where the releases are. `TARKKA_UPDATE_SERVER` names another when Tarkka is built, to try an
/// update out. It isn't read as Tarkka runs, so nothing on the computer can redirect an installed
/// one.
const SERVER: &str = match option_env!("TARKKA_UPDATE_SERVER") {
    Some(server) => server,
    None => "https://updates.pensivecode.com",
};

/// How long the server has to answer with its releases, and then to send a package, before Tarkka
/// gives up. Velopack would wait forever.
const ANSWER_MS: u64 = 30_000;
const PACKAGE_MS: u64 = 60 * 60 * 1000;

/// A Tarkka that Velopack installed and can update.
pub struct Installed {
    velopack: UpdateManager,
    /// Every update a check found, by version. A later check can find a newer one while an older
    /// one is about to be downloaded.
    found: Mutex<HashMap<String, UpdateInfo>>,
    running: Running,
}

impl fmt::Debug for Installed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Installed").finish_non_exhaustive()
    }
}

impl Installed {
    /// The Tarkka running, unless something else installed it, such as Cargo, or `apt` or `dnf`,
    /// which update what they install themselves.
    pub fn find() -> Option<Self> {
        let velopack = UpdateManager::new(Server::new(SERVER), None, None).ok()?;
        let install = auto_locate_app_manifest(LocationContext::FromCurrentExe).ok()?;
        Some(Self::new(velopack, &install.get_packages_dir()))
    }

    /// `packages` is the folder Velopack downloads updates to.
    fn new(velopack: UpdateManager, packages: &Path) -> Self {
        Self {
            velopack,
            found: Mutex::default(),
            running: Running::new(packages),
        }
    }

    fn found(&self, version: &str) -> Result<UpdateInfo> {
        let found = self.found.lock().unwrap();
        let update = found.get(version).cloned();
        update.context("That version hasn't been found on the server")
    }
}

impl UpdateBackend for Installed {
    fn check(&self) -> Result<Option<Update>> {
        let UpdateCheck::UpdateAvailable(update) = self.velopack.check_for_updates()? else {
            return Ok(None);
        };
        let version = update.TargetFullRelease.Version.clone();
        // Velopack keeps the releases in between to itself, so this asks for the list again.
        let releases = newer_than(
            &self.velopack.get_current_version(),
            self.velopack.get_release_feed()?,
        );
        let mut found = self.found.lock().unwrap();
        found.insert(version.clone(), *update);
        Ok(Some(Update { version, releases }))
    }

    fn download(&self, version: &str, progress: &(dyn Fn(f32) + Sync)) -> Result<()> {
        let update = self.found(version)?;
        let (sender, percents) = mpsc::channel::<i16>();
        thread::scope(|scope| {
            // Ends when the download does, which drops the sender.
            scope.spawn(|| {
                // When a patch doesn't apply, Velopack starts over with the whole package.
                let mut furthest = 0;
                for percent in percents {
                    furthest = furthest.max(percent);
                    progress(f32::from(furthest) / 100.);
                }
            });
            self.velopack.download_updates(&update, Some(sender))
        })?;
        // It says nothing about a package it already had.
        progress(1.);
        Ok(())
    }

    fn closes_another(&self) -> Result<bool> {
        // Elsewhere Velopack swaps the app and leaves the others running the old one.
        Ok(cfg!(windows) && self.running.another()?)
    }

    fn install_on_exit(&self, version: &str) -> Result<()> {
        let update = self.found(version)?;
        let (silent, restart) = (false, true);
        let arguments: [&str; 0] = [];
        (self.velopack).wait_exit_then_apply_updates(&update, silent, restart, arguments)?;
        Ok(())
    }
}

/// A file that every Tarkka running from the same install holds a shared lock on, which the system
/// lets go of however it exits.
struct Running(io::Result<File>);

impl Running {
    fn new(packages: &Path) -> Self {
        let open = || {
            fs::create_dir_all(packages)?;
            let file = File::create(packages.join(".tarkka_running"))?;
            file.lock_shared()?;
            Ok(file)
        };
        Self(open())
    }

    /// Whether another Tarkka holds it too.
    fn another(&self) -> Result<bool> {
        let file = match &self.0 {
            Ok(file) => file,
            Err(error) => anyhow::bail!("Couldn't tell if another Tarkka is open: {error}"),
        };
        // Its own lock would be in the way.
        file.unlock()?;
        let alone = file.try_lock();
        if alone.is_ok() {
            file.unlock()?;
        }
        file.lock_shared()?;
        match alone {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

/// The releases in `feed` newer than `running`, the newest first.
fn newer_than(running: &Version, feed: VelopackAssetFeed) -> Vec<Release> {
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
struct Server {
    releases: HttpSource,
    packages: HttpSource,
}

impl Server {
    fn new(url: &str) -> Self {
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

#[cfg(test)]
mod tests;
