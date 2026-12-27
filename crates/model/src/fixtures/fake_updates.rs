//! An `UpdateBackend` whose server is a list of releases in memory, for a Tarkka at 0.1.0.

use std::sync::{Mutex, MutexGuard};

use anyhow::{Context as _, Result, bail};

use crate::{Release, Update, UpdateBackend};

/// The version it says is running.
const RUNNING: [u64; 3] = [0, 1, 0];

#[derive(Debug)]
pub struct FakeUpdates(Mutex<Server>);

#[derive(Debug, Default)]
struct Server {
    releases: Vec<Release>,
    offline: bool,
    another_open: bool,
    page: Option<String>,
    found: Option<String>,
    downloaded: Option<String>,
    installs: Option<String>,
}

/// With [`FakeUpdates::releases`] published.
impl Default for FakeUpdates {
    fn default() -> Self {
        Self::with(Self::releases())
    }
}

impl FakeUpdates {
    /// The newest of [`Self::releases`].
    pub const VERSION: &str = "0.2.1";

    pub fn with(releases: Vec<Release>) -> Self {
        let fake = Self(Mutex::default());
        fake.publish(releases);
        fake
    }

    /// Two releases newer than the one running, the newest first.
    pub fn releases() -> Vec<Release> {
        let release = |version: &str, notes: &str| Release {
            version: version.into(),
            notes: notes.into(),
        };
        vec![
            release(
                Self::VERSION,
                "- Fixed a crash when a worktree is deleted while its diff is open",
            ),
            release(
                "0.2.0",
                "**Updates.** Tarkka says when there's a new version, and installs it when you \
                 click **Update**.\n\n\
                 - Review a pull request's changes commit by commit\n\
                 - `Ctrl G` goes to a line in the file shown\n\
                 - Diffs of files with very long lines open about twice as fast\n\
                 - Fixed the branch menu closing when a fetch finishes",
            ),
        ]
    }

    /// The update a check finds before anything else is published.
    pub fn update() -> Update {
        let found = Self::default().check();
        found.unwrap().expect("the samples are newer")
    }

    /// Replaces the releases on the server.
    pub fn publish(&self, releases: Vec<Release>) {
        self.server().releases = releases;
    }

    /// Makes every call fail, or stops that.
    pub fn go_offline(&self, offline: bool) {
        self.server().offline = offline;
    }

    /// Has every update found from now on be one that the user downloads from `page`.
    pub fn only_from(&self, page: &str) {
        self.server().page = Some(page.into());
    }

    /// Opens another Tarkka that installing an update closes, or closes it.
    pub fn open_another(&self, open: bool) {
        self.server().another_open = open;
    }

    /// The version it installs once the app exits, if it was asked to.
    pub fn installs(&self) -> Option<String> {
        self.server().installs.clone()
    }

    fn server(&self) -> MutexGuard<'_, Server> {
        self.0.lock().unwrap()
    }

    fn online(&self) -> Result<MutexGuard<'_, Server>> {
        let server = self.server();
        if server.offline {
            bail!("The update server can't be reached");
        }
        Ok(server)
    }
}

fn parsed(version: &str) -> Vec<u64> {
    let parts = version.split('.').map(str::parse);
    parts.collect::<Result<_, _>>().expect("a plain version")
}

impl UpdateBackend for FakeUpdates {
    fn check(&self) -> Result<Option<Update>> {
        let mut server = self.online()?;
        let mut releases = server.releases.clone();
        releases.retain(|release| parsed(&release.version) > RUNNING.to_vec());
        releases.sort_by_key(|release| std::cmp::Reverse(parsed(&release.version)));
        let newest = releases.first().map(|release| release.version.clone());
        server.found.clone_from(&newest);
        Ok(newest.map(|version| Update {
            version,
            releases,
            page: server.page.clone(),
        }))
    }

    fn download(&self, version: &str, progress: &(dyn Fn(f32) + Sync)) -> Result<()> {
        let mut server = self.online()?;
        (server.found.as_deref())
            .filter(|found| *found == version)
            .context("No check found that version")?;
        for share in [0.25, 0.5, 0.75, 1.] {
            progress(share);
        }
        server.downloaded = Some(version.into());
        Ok(())
    }

    fn closes_another(&self) -> Result<bool> {
        Ok(self.server().another_open)
    }

    fn install_on_exit(&self, version: &str) -> Result<()> {
        let mut server = self.online()?;
        (server.downloaded.as_deref())
            .filter(|downloaded| *downloaded == version)
            .context("That version isn't downloaded")?;
        server.installs = Some(version.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
