//! The title bar's Update button, on every window while there's a newer Tarkka: the changelog under
//! the pointer, and downloading the update and restarting into it, or opening the page that has it.

use std::{rc::Rc, time::Duration};

use components::{UpdateButton, UpdateState};
use gpui::{App, Context, SharedString, Task, Window, prelude::*};
use markdown::Document;
use model::{Claim, Notice, Origin, Update, UpdateStatus, Updates};

use super::{
    Tarkka,
    quitting::{Asks, Leaving, Quitting},
};
use crate::{control_notice::ControlNotice, view_callback, view_callback_with};

/// How long the pointer rests on the button before the changelog shows.
const REST: Duration = Duration::from_millis(300);
/// How long the changelog stays after the pointer leaves, to give it time to cross onto it.
const LINGER: Duration = Duration::from_millis(250);

/// The Update button, as the control its notices are about.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct UpdateControl;

/// What a window keeps for its Update button.
#[derive(Default)]
pub(super) struct Updating {
    pub notice: ControlNotice<UpdateControl>,
    /// Whether this window waits for the update, so it says how that failed.
    waiting: bool,
    claim: Option<Claim>,
    /// Whether the pointer is on the button, and on the changelog.
    pointed: [bool; 2],
    changelog: Option<Changelog>,
    /// Shows or closes the changelog.
    turning: Option<Task<()>>,
}

struct Changelog {
    version: SharedString,
    notes: Rc<Document>,
}

impl Changelog {
    fn new(update: &Update) -> Self {
        let notes = match &*update.releases {
            // The card's title names it.
            [release] => release.notes.clone(),
            releases => {
                let releases = releases.iter().map(|release| {
                    let notes = match release.notes.trim() {
                        "" => "No notes",
                        notes => notes,
                    };
                    format!("### {}\n\n{notes}", release.version)
                });
                releases.collect::<Vec<_>>().join("\n\n")
            }
        };
        Self {
            version: update.version.clone().into(),
            notes: Document::docs(&notes).into(),
        }
    }
}

/// The parts the pointer can be on, which index [`Updating::pointed`].
#[derive(Clone, Copy)]
enum Part {
    Button,
    Changelog,
}

impl Tarkka {
    /// The Update button, unless this is the newest Tarkka or it doesn't look for updates.
    pub(super) fn update_button(&self, cx: &Context<Self>) -> Option<UpdateButton> {
        let updates = Updates::try_global(cx)?;
        let (update, status) = updates.read(cx).found()?;
        let button = UpdateButton::new(match status {
            _ if update.page.is_some() => UpdateState::Elsewhere,
            UpdateStatus::Available => UpdateState::Available,
            UpdateStatus::Downloading(share) => UpdateState::Downloading(share),
            UpdateStatus::Downloaded => UpdateState::Downloaded,
        });
        let point = |part| {
            view_callback_with(cx, move |this: &mut Self, on, _, cx| {
                this.point_at_update(part, on, cx)
            })
        };
        let notice = self.updating.notice.tooltip(UpdateControl, cx);
        Some(
            button
                .outcome(self.updating.notice.tone(UpdateControl))
                .notice(notice.map(IntoElement::into_any_element))
                .when_some(self.updating.changelog.as_ref(), |button, changelog| {
                    button.changelog(changelog.version.clone(), changelog.notes.clone())
                })
                .on_hover(point(Part::Button))
                .on_hover_card(point(Part::Changelog))
                .on_click(view_callback(cx, Self::use_update)),
        )
    }

    fn point_at_update(&mut self, part: Part, on: bool, cx: &mut Context<Self>) {
        self.updating.pointed[part as usize] = on;
        let pointed = self.updating.pointed.contains(&true);
        if pointed == self.updating.changelog.is_some() {
            self.updating.turning = None;
            return;
        }
        let wait = if pointed { REST } else { LINGER };
        self.updating.turning = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.show_changelog(pointed, cx))
                .ok();
        }));
    }

    pub(super) fn show_changelog(&mut self, show: bool, cx: &mut Context<Self>) {
        let updates = Updates::try_global(cx).filter(|_| show);
        let found = updates
            .as_ref()
            .and_then(|updates| updates.read(cx).found());
        self.updating.changelog = found.map(|(update, _)| Changelog::new(update));
        cx.notify();
    }

    /// While the window is active and waits for the update, it says how that failed, so a toast
    /// doesn't.
    pub(super) fn claim_update(&mut self, window: &Window, cx: &App) {
        let shows = self.updating.waiting && window.is_window_active();
        let updates = Updates::try_global(cx).filter(|_| shows);
        self.updating.claim = updates.map(|updates| updates.read(cx).claim());
    }

    /// Downloads the update, then restarts into it, or only restarts once it's downloaded. When
    /// Tarkka can't install it, this opens the page that has it.
    fn use_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(updates) = Updates::try_global(cx).filter(|_| !self.updating.waiting) else {
            return;
        };
        let Some((update, status)) = updates.read(cx).found() else {
            return;
        };
        if let Some(page) = &update.page {
            cx.open_url(page);
            return;
        }
        match status {
            UpdateStatus::Available => {
                let failed = update.download_failed();
                let download =
                    |updates: &mut Updates, cx: &mut Context<Updates>| updates.download(cx);
                let restart = |this: &mut Self, (), window: &mut Window, cx: &mut Context<Self>| {
                    this.restart_to_update(window, cx);
                };
                self.wait_for_update(download, failed, restart, window, cx);
            }
            UpdateStatus::Downloading(_) => {}
            UpdateStatus::Downloaded => self.restart_to_update(window, cx),
        }
    }

    /// Quits and starts the new Tarkka, once nothing would be lost.
    fn restart_to_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_leave(Leaving::Update, window, cx) {
            self.leave(Leaving::Update, window, cx);
        }
    }

    /// Installs the update, unless that closes another Tarkka, which it asks about first. It's the
    /// last question, so one opened while the others were answered counts too.
    pub(super) fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(failed) = self.install_failed(cx) else {
            return;
        };
        let closes_another =
            |updates: &mut Updates, cx: &mut Context<Updates>| updates.closes_another(cx);
        let then = |this: &mut Self, another, window: &mut Window, cx: &mut Context<Self>| {
            if another {
                let (leaving, asks) = (Leaving::Update, Asks::Another);
                this.ask_before_quitting(Quitting { leaving, asks }, window, cx);
            } else {
                this.install_update_now(window, cx);
            }
        };
        self.wait_for_update(closes_another, failed, then, window, cx);
    }

    /// Has the update installed once Tarkka quits, then quits.
    pub(super) fn install_update_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(failed) = self.install_failed(cx) else {
            return;
        };
        let install =
            |updates: &mut Updates, cx: &mut Context<Updates>| updates.install_on_exit(cx);
        self.wait_for_update(install, failed, close_every_window, window, cx);
    }

    /// What a failure to install the update is titled, unless there's none or the window already
    /// waits for it.
    fn install_failed(&self, cx: &App) -> Option<String> {
        let updates = Updates::try_global(cx).filter(|_| !self.updating.waiting)?;
        let (update, _) = updates.read(cx).found()?;
        Some(update.install_failed())
    }

    /// Calls `then` with what `start` found once it's done, or says on the button that it `failed`.
    fn wait_for_update<T: 'static>(
        &mut self,
        start: impl FnOnce(&mut Updates, &mut Context<Updates>) -> Task<anyhow::Result<T>>,
        failed: String,
        then: fn(&mut Self, T, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(updates) = Updates::try_global(cx) else {
            return;
        };
        self.updating.waiting = true;
        // Claimed now, as it may fail before the next frame claims it.
        self.claim_update(window, cx);
        let working = updates.update(cx, start);
        cx.spawn_in(window, async move |this, cx| {
            let result = working.await;
            this.update_in(cx, |this, window, cx| {
                this.updating.waiting = false;
                match result {
                    Ok(found) => then(this, found, window, cx),
                    Err(error) => {
                        let notice = Notice::failed(failed, Origin::Update, &error);
                        this.updating.notice.show(
                            UpdateControl,
                            notice,
                            |this| &mut this.updating.notice,
                            cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Which quits, as closing the last one does.
fn close_every_window(_: &mut Tarkka, (): (), window: &mut Window, cx: &mut Context<Tarkka>) {
    for other in cx.windows() {
        // This one is in use, so it can't be reached here.
        other.update(cx, |_, window, _| window.remove_window()).ok();
    }
    window.remove_window();
}
