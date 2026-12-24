use gpui::{div, prelude::*};
use strum::{IntoStaticStr, VariantArray};
use theme::dp;

use super::{ConfirmButton, ConfirmState};
use crate::{IconName, Tone};

#[derive(Clone, Copy, VariantArray, IntoStaticStr)]
enum Shape {
    Idle,
    Armed,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, VariantArray, IntoStaticStr)]
enum Kind {
    #[strum(serialize = "A row's trash")]
    Trash,
    #[strum(serialize = "Abort in a header")]
    Abort,
    #[strum(serialize = "Labeled in a header")]
    Labeled,
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("confirm_button", "gallery", || {
            crate::Gallery::new("ConfirmButton")
                .matrix("States", Kind::VARIANTS, Shape::VARIANTS, |kind, shape| {
                    // Each its own, so no two share an animation's state.
                    let id = format!("{}-{}", <&str>::from(kind), <&str>::from(shape));
                    let button = match kind {
                        Kind::Trash => ConfirmButton::new(id, IconName::Trash2, "Delete?")
                            .tooltip("Delete worktree"),
                        Kind::Abort => ConfirmButton::new(id, IconName::X, "Abort rebase?")
                            .icon_color(|colors| colors.diff_removed)
                            .bordered(),
                        Kind::Labeled => {
                            ConfirmButton::new(id, IconName::Check, "Mark resolved anyway?")
                                .label("Mark resolved")
                                .icon_color(|colors| colors.text)
                                .bordered()
                        }
                    };
                    let (running, done, failed) = match kind {
                        Kind::Trash => ("Deleting…", "Deleted", "Couldn't delete"),
                        Kind::Abort => ("Aborting…", "Aborted", "Couldn't abort"),
                        Kind::Labeled => ("Marking…", "Marked", "Couldn't mark it"),
                    };
                    let state = match shape {
                        Shape::Idle => ConfirmState::Idle,
                        Shape::Armed => ConfirmState::Armed,
                        Shape::Running => ConfirmState::Running(running.into()),
                        Shape::Done => ConfirmState::Done(Tone::Success, done.into()),
                        Shape::Failed => ConfirmState::Done(Tone::Error, failed.into()),
                    };
                    // Right-aligned, as the button stands, so it stretches to the left.
                    let cell = div().flex().justify_end().w(dp(180.));
                    cell.child(button.state(state)).into_any_element()
                })
                .into_any_element()
        })
        .size(1120., 280.),
    ]
}
