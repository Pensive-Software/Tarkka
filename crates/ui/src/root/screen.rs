//! What a window shows under Settings, the mocks and its dialogs: the wait at launch, the landing
//! screen or a project, with what's kept for as long as that project is shown.

use gpui::{Entity, Subscription, WeakFocusHandle};
use model::{ProjectId, RunKind};

use crate::{project::ProjectView, settings::SettingsView};

pub(super) enum Screen {
    /// The first window shows nothing until launch opens a project, so the landing screen doesn't
    /// flash before it.
    Launching(Launch),
    Landing,
    Project(ShownProject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Launch {
    Waiting,
    /// Waiting for longer than [`super::SLOW_LAUNCH`], so a spinner shows.
    Slow,
}

pub(super) struct ShownProject {
    pub(super) id: ProjectId,
    pub(super) view: Entity<ProjectView>,
    /// Set while the palette is open over the project.
    pub(super) palette: Option<OpenedPalette>,
    /// The trust dialog was answered Not now. It asks again when the window next opens the
    /// project.
    pub(super) not_now: bool,
    /// The run configuration picked for the Run button, by kind and name, so it stays picked as
    /// others come and go. None until one is picked.
    pub(super) run_choice: Option<(RunKind, String)>,
    /// Hearing the view's gear and its wish for trust.
    _subscriptions: [Subscription; 2],
}

pub(super) struct OpenedPalette {
    /// What had the focus before it opened, which gets it back when it closes.
    pub(super) previous: Option<WeakFocusHandle>,
}

pub(super) struct ShownSettings {
    pub(super) view: Entity<SettingsView>,
    pub(super) _subscriptions: [Subscription; 2],
}

impl Screen {
    pub(super) fn project(&self) -> Option<&ShownProject> {
        match self {
            Self::Project(shown) => Some(shown),
            Self::Launching(_) | Self::Landing => None,
        }
    }

    pub(super) fn project_mut(&mut self) -> Option<&mut ShownProject> {
        match self {
            Self::Project(shown) => Some(shown),
            Self::Launching(_) | Self::Landing => None,
        }
    }

    pub(super) fn close_palette(&mut self) -> Option<OpenedPalette> {
        self.project_mut()?.palette.take()
    }

    /// Shows `view` of project `id`, with `subscriptions` hearing its events. Another worktree of
    /// the project shown keeps what's kept for the project, and another project starts afresh.
    pub(super) fn show(
        &mut self,
        id: ProjectId,
        view: Entity<ProjectView>,
        subscriptions: [Subscription; 2],
    ) {
        match self.project_mut() {
            Some(shown) if shown.id == id => {
                shown.view = view;
                shown._subscriptions = subscriptions;
            }
            _ => {
                *self = Self::Project(ShownProject {
                    id,
                    view,
                    palette: None,
                    not_now: false,
                    run_choice: None,
                    _subscriptions: subscriptions,
                })
            }
        }
    }
}
