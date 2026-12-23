use std::time::Duration;

use gpui::{AnyView, App, Context, Window};
use model::{
    GitProblem, GitVersion, Notice, Notices, Origin, Platform, Severity,
    fixtures::{self, TARKKA},
};

use super::NoticeOverlay;
use crate::mock_window;

/// The tarkka project's window after the samples below, with their toasts folded into the
/// badge if `fold`, and the list open if `open`.
fn window(fold: bool, open: bool, window: &mut Window, cx: &mut App) -> AnyView {
    Notices::global(cx).update(cx, |notices, cx| {
        samples(notices, cx);
        if fold {
            let toasts: Vec<u64> = notices.toasts().iter().map(|(id, _)| *id).collect();
            for id in toasts {
                notices.fold(id, cx);
            }
        }
    });
    let tarkka = mock_window::tarkka(Some(TARKKA), window, cx);
    if open {
        let overlay = tarkka.read(cx).notices();
        overlay.update(cx, NoticeOverlay::toggle_list);
    }
    tarkka.into()
}

/// Four minutes ago, a settings warning three times and a settings error. A minute ago, a
/// worktree the sample data doesn't have.
fn samples(notices: &mut Notices, cx: &mut Context<Notices>) {
    let start = fixtures::as_of();
    let notice = |severity, origin, title: &str, detail: &str| Notice {
        severity,
        origin,
        title: title.to_string().into(),
        detail: Some(detail.to_string().into()),
    };
    notices.as_of = Some(start);
    for _ in 0..3 {
        notices.report(
            notice(
                Severity::Warning,
                Origin::Config,
                "Setting ignored",
                "`palette.blur` isn't a setting",
            ),
            cx,
        );
    }
    notices.report(
        notice(
            Severity::Error,
            Origin::Config,
            "Couldn't read settings.toml",
            "line 14: expected a boolean",
        ),
        cx,
    );
    notices.as_of = Some(start + Duration::from_secs(180));
    notices.report(
        notice(
            Severity::Error,
            Origin::Fixture,
            "Couldn't read changes",
            "~/code/harbor-wt/tooltip-clip is not in a sample repository",
        ),
        cx,
    );
    notices.as_of = Some(start + Duration::from_secs(240));
}

/// What Tarkka shows when it starts with a Git older than it needs, on Linux, so the text
/// doesn't change with the machine that renders it.
fn git_too_old(window: &mut Window, cx: &mut App) -> AnyView {
    let problem = GitProblem::TooOld {
        path: "/usr/bin/git".into(),
        version: GitVersion::new(2, 34, 1),
    };
    Notices::global(cx).update(cx, |notices, cx| {
        notices.as_of = Some(fixtures::as_of());
        notices.report(problem.notice(Platform::Linux), cx);
    });
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock_window::mock("notices", "toasting", |w, cx| window(false, false, w, cx)),
        mock_window::mock("notices", "folded", |w, cx| window(true, false, w, cx)),
        mock_window::mock("notices", "list_open", |w, cx| window(true, true, w, cx)),
        mock_window::mock("notices", "git_too_old", git_too_old),
    ]
}
