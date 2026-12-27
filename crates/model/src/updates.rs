//! Updates to Tarkka itself: the newest one found, how far along it is, and the backend that finds
//! and installs it.

use std::{fmt::Debug, sync::Arc};

use anyhow::Result;
use futures::{StreamExt, channel::mpsc};
use gpui::{App, Context, Entity, Global, Task};

use crate::{Backend, Claim, Claims, Failure, Origin};

/// A Tarkka newer than the one running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// What it changes: its own release, then each one before it that's newer than the one running.
    pub releases: Vec<Release>,
    /// The web page to download it from, for a Tarkka that can't install it, such as one from a
    /// `.deb`.
    pub page: Option<String>,
}

impl Update {
    /// What a failure to download it is titled.
    pub fn download_failed(&self) -> String {
        format!("Couldn't download Tarkka {}", self.version)
    }

    /// The same, for installing it.
    pub fn install_failed(&self) -> String {
        format!("Couldn't install Tarkka {}", self.version)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// In Markdown. Empty when nobody wrote any.
    pub notes: String,
}

pub trait UpdateBackend: Send + Sync + Debug {
    /// The newest release, if it's newer than the Tarkka running.
    fn check(&self) -> Result<Option<Update>>;
    /// Downloads the update to `version`, which [`Self::check`] found. It gives `progress` how much
    /// of it there is so far, from 0 to 1.
    fn download(&self, version: &str, progress: &(dyn Fn(f32) + Sync)) -> Result<()>;
    /// Whether installing an update also closes another Tarkka that's running, without asking about
    /// its unsaved edits.
    fn closes_another(&self) -> Result<bool>;
    /// Installs the update to `version`, which [`Self::download`] downloaded, once this process
    /// exits, then starts it.
    fn install_on_exit(&self, version: &str) -> Result<()>;
}

/// How far along an update is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UpdateStatus {
    Available,
    /// How much of it there is, from 0 to 1.
    Downloading(f32),
    Downloaded,
}

#[derive(Default)]
pub struct Updates {
    /// None where Tarkka doesn't look for updates, such as in a browser or a build nobody installed.
    backend: Option<Backend<dyn UpdateBackend>>,
    found: Option<(Arc<Update>, UpdateStatus)>,
    claims: Claims,
}

struct GlobalUpdates(Entity<Updates>);

impl Global for GlobalUpdates {}

impl Updates {
    pub fn new(backend: Option<Arc<dyn UpdateBackend>>) -> Self {
        Self {
            backend: backend.map(|backend| Backend::new(backend, Origin::Update)),
            ..Self::default()
        }
    }

    /// The app's updates, unless it set none.
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        Some(cx.try_global::<GlobalUpdates>()?.0.clone())
    }

    pub fn set_global(updates: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalUpdates(updates));
    }

    /// The newest update found and how far along it is.
    pub fn found(&self) -> Option<(&Arc<Update>, UpdateStatus)> {
        let (update, status) = self.found.as_ref()?;
        Some((update, *status))
    }

    /// Held by a control that shows how a download or an install failed.
    pub fn claim(&self) -> Claim {
        self.claims.claim(())
    }

    /// Looks for an update, unless one is already downloading or downloaded. A failure doesn't
    /// interrupt, since nobody asked for this.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.as_ref().filter(|_| !self.started()) else {
            return;
        };
        let checking = backend.call(
            Failure::quiet("Couldn't check for updates"),
            |backend| backend.check(),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(found) = checking.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.started() {
                    this.found = found.map(|update| (Arc::new(update), UpdateStatus::Available));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn started(&self) -> bool {
        let status = self.found.as_ref().map(|(_, status)| status);
        status.is_some_and(|status| *status != UpdateStatus::Available)
    }

    /// Downloads the update that's available, or does nothing when none is. It goes on without the
    /// task it returns.
    pub fn download(&mut self, cx: &mut Context<Self>) -> Task<Result<()>> {
        let (Some(backend), Some((update, status @ UpdateStatus::Available))) =
            (&self.backend, &mut self.found)
        else {
            return Task::ready(Ok(()));
        };
        *status = UpdateStatus::Downloading(0.);
        let version = update.version.clone();
        let (sender, mut progress) = mpsc::unbounded();
        let downloading = backend.call(
            Failure::unless_claimed(update.download_failed(), &self.claims, ()),
            move |backend| {
                backend.download(&version, &|share| {
                    // Nobody is left to tell once the app is quitting.
                    sender.unbounded_send(share).ok();
                })
            },
            cx,
        );
        cx.notify();
        let (done, downloaded) = futures::channel::oneshot::channel();
        cx.spawn(async move |this, cx| {
            // Ends when the download does, which drops the sender.
            while let Some(share) = progress.next().await {
                this.update(cx, |this, cx| {
                    this.set_status(UpdateStatus::Downloading(share), cx)
                })
                .ok();
            }
            let result = downloading.await;
            let status = match result {
                Ok(()) => UpdateStatus::Downloaded,
                Err(_) => UpdateStatus::Available,
            };
            this.update(cx, |this, cx| this.set_status(status, cx)).ok();
            done.send(result).ok();
        })
        .detach();
        cx.background_executor()
            .spawn(async move { downloaded.await? })
    }

    fn set_status(&mut self, to: UpdateStatus, cx: &mut Context<Self>) {
        if let Some((_, status)) = &mut self.found {
            *status = to;
            cx.notify();
        }
    }

    /// Whether installing the update also closes another Tarkka that's running, and loses what's
    /// unsaved in it.
    pub fn closes_another(&self, cx: &mut Context<Self>) -> Task<Result<bool>> {
        let (Some(backend), Some((update, _))) = (&self.backend, &self.found) else {
            return Task::ready(Ok(false));
        };
        backend.call(
            Failure::unless_claimed(update.install_failed(), &self.claims, ()),
            |backend| backend.closes_another(),
            cx,
        )
    }

    /// Has the update that was downloaded installed and started once the app quits, which is up to
    /// the caller.
    pub fn install_on_exit(&self, cx: &mut Context<Self>) -> Task<Result<()>> {
        let (Some(backend), Some((update, UpdateStatus::Downloaded))) =
            (&self.backend, &self.found)
        else {
            return Task::ready(Err(anyhow::anyhow!("No update has been downloaded")));
        };
        let version = update.version.clone();
        backend.call(
            Failure::unless_claimed(update.install_failed(), &self.claims, ()),
            move |backend| backend.install_on_exit(&version),
            cx,
        )
    }

    /// Shows `update` as this far along, for a mock to hold still.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show(&mut self, update: Update, status: UpdateStatus) {
        self.found = Some((Arc::new(update), status));
    }
}

#[cfg(test)]
mod tests;
