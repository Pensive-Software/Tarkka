use gpui::{AnyElement, div, prelude::*};
use markdown::Document;
use theme::{Dp, dp};

use super::{UpdateButton, UpdateState};
use crate::{RunButton, TitleBar, Tone, Tooltip};

const NOTES: &str = "- Review a pull request's changes commit by commit\n\
                     - `Ctrl G` goes to a line in the file shown\n\
                     - Fixed the branch menu closing when a fetch finishes";

impl UpdateButton {
    /// Starts with the notes scrolled this far, as a wheel would.
    fn scrolled(mut self, by: Dp) -> Self {
        self.scrolled = by;
        self
    }
}

/// `button` in a title bar beside the badge and Run, under its own `id`, so no two share the
/// button's state.
fn bar(id: &'static str, button: UpdateButton) -> AnyElement {
    div()
        .id(id)
        .w(dp(640.))
        .child(
            TitleBar::new(None)
                .controls(true)
                .notices(0, 1, false)
                .update(button)
                .run(RunButton::new(Vec::new(), None)),
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("update_button", "gallery", || {
            let changelog = |state, notes: &str| {
                UpdateButton::new(state).changelog("0.2.1", Document::docs(notes).into())
            };
            // `room` for what hangs under the button.
            let open = |(label, room, button)| {
                let open = div().h(dp(room)).child(bar(label, button));
                (label, open.into_any_element())
            };
            let long = NOTES.to_owned() + &format!("\n\n**Earlier**\n\n{NOTES}").repeat(5);
            crate::Gallery::new("UpdateButton")
                .section(
                    "States",
                    [
                        ("Available", UpdateState::Available),
                        ("Downloading", UpdateState::Downloading(0.45)),
                        (
                            "Downloaded, with the restart put off",
                            UpdateState::Downloaded,
                        ),
                    ]
                    .map(|(label, state)| (label, bar(label, UpdateButton::new(state)))),
                )
                .section(
                    "What it changes",
                    [
                        (
                            "Before it's clicked",
                            190.,
                            changelog(UpdateState::Available, NOTES),
                        ),
                        (
                            "When Tarkka can't install it",
                            190.,
                            changelog(UpdateState::Elsewhere, NOTES),
                        ),
                        (
                            "While it downloads",
                            190.,
                            changelog(UpdateState::Downloading(0.45), NOTES),
                        ),
                        (
                            "Long notes scroll",
                            430.,
                            changelog(UpdateState::Available, &long),
                        ),
                        (
                            "Scrolled partway",
                            430.,
                            changelog(UpdateState::Available, &long).scrolled(dp(100.)),
                        ),
                        (
                            "Scrolled to the end",
                            430.,
                            changelog(UpdateState::Available, &long).scrolled(dp(9999.)),
                        ),
                        ("No notes", 120., changelog(UpdateState::Downloaded, "")),
                    ]
                    .map(open),
                )
                .section(
                    "Failed",
                    [(
                        "The download",
                        120.,
                        UpdateButton::new(UpdateState::Available)
                            .outcome(Tone::Error)
                            .notice(Some(
                                Tooltip::new("Couldn't download Tarkka 0.2.1")
                                    .tone(Tone::Error)
                                    .detail("The update server can't be reached")
                                    .into_any_element(),
                            )),
                    )]
                    .map(open),
                )
                .into_any_element()
        })
        .size(800., 2900.),
    ]
}
