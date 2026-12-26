use gpui::{div, prelude::*};
use theme::dp;

use super::{TitleBar, TitleBarCrumb, TitleBarHead, TitleBarProject};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("title_bar", "gallery", || {
            let bar = |title_bar: TitleBar| div().w(dp(960.)).child(title_bar).into_any_element();
            let tarkka = TitleBarProject {
                initial: "P".into(),
                name: "tarkka".into(),
                head: Some(TitleBarHead::Branch("feat/command-palette".into())),
                worktrees: 1,
            };
            crate::Gallery::new("TitleBar")
                .section(
                    "Project open",
                    [(
                        "With window controls, as on Linux and Windows",
                        bar(TitleBar::new(Some(tarkka)).controls(true)),
                    )],
                )
                .section(
                    "Worktrees",
                    [
                        (
                            "Past its main worktree, a button says how many it has",
                            bar(TitleBar::new(Some(TitleBarProject {
                                initial: "H".into(),
                                name: "harbor".into(),
                                head: Some(TitleBarHead::Branch("morgan/ui-scaling".into())),
                                worktrees: 6,
                            }))
                            .controls(true)),
                        ),
                        (
                            "The branch's menu open under it",
                            div()
                                .w(dp(960.))
                                .h(dp(360.))
                                .child(
                                    TitleBar::new(Some(TitleBarProject {
                                        initial: "H".into(),
                                        name: "harbor".into(),
                                        head: Some(TitleBarHead::Branch(
                                            "morgan/ui-scaling".into(),
                                        )),
                                        worktrees: 6,
                                    }))
                                    .controls(true)
                                    .menu(
                                        TitleBarCrumb::Branch,
                                        crate::command_palette::menu_mock(),
                                    ),
                                )
                                .into_any_element(),
                        ),
                    ],
                )
                .section(
                    "No branch checked out",
                    [
                        (
                            "A detached head, by its commit",
                            bar(TitleBar::new(Some(TitleBarProject {
                                initial: "P".into(),
                                name: "tarkka".into(),
                                head: Some(TitleBarHead::Detached("5e35ea9".into())),
                                worktrees: 5,
                            }))
                            .controls(true)),
                        ),
                        (
                            "Partway through a rebase, which moves the branch once it ends",
                            bar(TitleBar::new(Some(TitleBarProject {
                                initial: "H".into(),
                                name: "harbor".into(),
                                head: Some(TitleBarHead::Rebasing("morgan/ui-scaling".into())),
                                worktrees: 3,
                            }))
                            .controls(true)),
                        ),
                    ],
                )
                .section(
                    "Restricted",
                    [(
                        "The repository isn't trusted",
                        bar(TitleBar::new(Some(TitleBarProject {
                            initial: "P".into(),
                            name: "tarkka".into(),
                            head: Some(TitleBarHead::Branch("feat/command-palette".into())),
                            worktrees: 1,
                        }))
                        .controls(true)
                        .restricted(true)),
                    )],
                )
                .section(
                    "Settings open",
                    [(
                        "Settings in place of the branch",
                        bar(TitleBar::new(Some(TitleBarProject {
                            initial: "P".into(),
                            name: "tarkka".into(),
                            head: Some(TitleBarHead::Branch("main".into())),
                            worktrees: 1,
                        }))
                        .controls(true)
                        .settings_open(true)),
                    )],
                )
                .section(
                    "Landing",
                    [(
                        "No project: only the controls",
                        bar(TitleBar::new(None).controls(true)),
                    )],
                )
                .section(
                    "Working",
                    [(
                        "Background work, the badge and Run, in that order",
                        bar(TitleBar::new(Some(TitleBarProject {
                            initial: "P".into(),
                            name: "tarkka".into(),
                            head: Some(TitleBarHead::Branch("main".into())),
                            worktrees: 1,
                        }))
                        .controls(true)
                        .activity(crate::Activity::progress("indexing", 0.62))
                        .notices(1, 3, false)
                        .run(crate::RunButton::new(
                            vec![crate::RunChoice {
                                name: "tarkka".into(),
                                command: "cargo run".into(),
                                section: "Project".into(),
                            }],
                            Some(0),
                        ))),
                    )],
                )
                .section(
                    "Notices held",
                    [
                        (
                            "Errors and warnings",
                            bar(TitleBar::new(None).notices(2, 1, false)),
                        ),
                        (
                            "Warnings only, list open",
                            bar(TitleBar::new(None).notices(0, 3, true)),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1088., 1660.),
    ]
}
