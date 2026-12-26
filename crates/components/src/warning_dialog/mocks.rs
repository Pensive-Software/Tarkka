use gpui::prelude::*;

use super::WarningDialog;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("warning_dialog", "gallery", || {
            let dialog = |id: &'static str, subject: &'static str| {
                WarningDialog::new(
                    id,
                    "Amend a pushed commit?",
                    subject,
                    "Amending replaces it with a new commit, so origin and this branch will \
                     disagree. The next push has to be a force push, which Tarkka can't do yet, \
                     so it happens in a terminal.",
                    "Amend anyway",
                )
            };
            crate::Gallery::new("WarningDialog")
                .section(
                    "Asking",
                    [
                        (
                            "With the key for Cancel",
                            dialog("keys", "5e35ea9 is on origin/feat/command-palette")
                                .cancel_keys(Some("Esc".into()))
                                .into_any_element(),
                        ),
                        (
                            "With an answer that loses work",
                            WarningDialog::new(
                                "discard",
                                "Save row.rs before closing?",
                                "crates/components/src/row.rs",
                                "Its edits aren't saved. Don't save throws them away and leaves \
                                 the file as it is on disk.",
                                "Save",
                            )
                            .cancel_keys(Some("Esc".into()))
                            .on_discard("Don't save", |_, _| {})
                            .into_any_element(),
                        ),
                        (
                            "With another way to go ahead",
                            WarningDialog::new(
                                "other",
                                "Save 2 files before committing?",
                                "row.rs, scope.rs",
                                "Their latest edits aren't saved or staged. Leave out commits \
                                 without them and keeps them in the editor.",
                                "Save both and commit",
                            )
                            .cancel_keys(Some("Esc".into()))
                            .on_other("Leave out", |_, _| {})
                            .into_any_element(),
                        ),
                        (
                            "A long subject",
                            dialog(
                                "long",
                                "5e35ea9 is on upstream/release/2026-12/hotfix-palette-crash-on-open",
                            )
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1120., 600.),
    ]
}
