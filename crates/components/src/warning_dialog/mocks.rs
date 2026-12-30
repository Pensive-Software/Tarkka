use gpui::prelude::*;

use super::{DialogComments, DialogFiles, WarningDialog};

fn files(place: Option<&'static str>, files: &[(&'static str, &'static str)]) -> DialogFiles {
    let files = files.iter();
    DialogFiles {
        place: place.map(Into::into),
        files: files
            .map(|&(name, folder)| (name.into(), folder.into()))
            .collect(),
    }
}

fn comment(on: &'static str, lines: &'static str, text: &'static str) -> DialogComments {
    DialogComments {
        on: on.into(),
        summary: None,
        comments: vec![(lines.into(), text.into())],
    }
}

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
                            "With the keys for both",
                            dialog("keys", "5e35ea9 is on origin/feat/command-palette")
                                .cancel_keys(Some("Esc".into()))
                                .confirm_keys(Some("Ctrl+Enter".into()))
                                .into_any_element(),
                        ),
                        (
                            "With an answer that loses work",
                            WarningDialog::new(
                                "discard",
                                "Save row.rs before closing?",
                                "crates/components/src/row.rs",
                                "",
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
                                "",
                                "",
                                "Save and commit",
                            )
                            .files(vec![files(
                                None,
                                &[
                                    ("row.rs", "crates/components/src"),
                                    ("scope.rs", "crates/components/src"),
                                ],
                            )])
                            .cancel_keys(Some("Esc".into()))
                            .on_other("Commit anyway", |_, _| {})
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
                        (
                            "About files in several places",
                            WarningDialog::new("files", "Save 3 files before quitting?", "", "", "Save all 3")
                                .files(vec![
                                    files(Some("tarkka"), &[("row.rs", "crates/components/src"), ("scope.rs", "crates/components/src")]),
                                    files(Some("harbor"), &[("layout.rs", "src/gui")]),
                                ])
                                .cancel_keys(Some("Esc".into()))
                                .on_discard("Don't save", |_, _| {})
                                .into_any_element(),
                        ),
                        (
                            "About a review",
                            WarningDialog::new(
                                "review",
                                "Copy your review summary and comment before quitting?",
                                "",
                                "Tarkka only keeps them until it quits.",
                                "Copy both as prompt",
                            )
                            .comments(
                                "Not sent:",
                                [DialogComments {
                                    summary: Some((
                                        "Summary".into(),
                                        "Two small things, nothing that has to wait.".into(),
                                    )),
                                    ..comment(
                                        "#418 Hold boats for late trains",
                                        "hold.rs:8-10",
                                        "Read these three in one go, so a train can't move between them.",
                                    )
                                }],
                            )
                            .cancel_keys(Some("Esc".into()))
                            .on_discard("Don't copy", |_, _| {})
                            .into_any_element(),
                        ),
                        (
                            "About comments",
                            WarningDialog::new(
                                "comments",
                                "Copy 2 comments before quitting?",
                                "",
                                "Tarkka only keeps them until it quits.",
                                "Copy both as prompt",
                            )
                            .comments(
                                "Not sent:",
                                [
                                    comment(
                                        "#418 Hold boats for late trains",
                                        "hold.rs:8-10",
                                        "Read these three in one go, so a train can't move between them.",
                                    ),
                                    comment(
                                        "Uncommitted changes in harbor",
                                        "layout.rs:41",
                                        "Name this for what it measures.",
                                    ),
                                ],
                            )
                            .cancel_keys(Some("Esc".into()))
                            .on_discard("Don't copy", |_, _| {})
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1120., 1310.),
    ]
}
