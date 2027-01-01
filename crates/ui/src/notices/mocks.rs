use std::time::Duration;

use gpui::{AnyView, App, Context, Window};
use model::{
    Detail, GitProblem, GitVersion, Notice, Notices, Origin, Platform, Severity,
    fixtures::{self, TARKKA},
};

use super::NoticeOverlay;
use crate::mock_window;

/// Folds the samples' toasts into the badge.
fn window(open: bool, window: &mut Window, cx: &mut App) -> AnyView {
    Notices::global(cx).update(cx, |notices, cx| {
        samples(notices, cx);
        if open {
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

/// A notice with the steps that fix it, those on Linux so the text doesn't change with the machine
/// that renders it.
fn git_too_old(window: &mut Window, cx: &mut App) -> AnyView {
    let problem = GitProblem::TooOld {
        path: "/usr/bin/git".into(),
        version: GitVersion::new(2, 34, 1),
    };
    Notices::global(cx).update(cx, |notices, cx| {
        notices.as_of = Some(fixtures::as_of());
        let notice = Notice {
            severity: Severity::Error,
            origin: Origin::Git,
            title: problem.title().into(),
            detail: Some(problem.detail(Platform::Linux)),
        };
        notices.report(notice, cx);
    });
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

/// What no control on screen could say.
fn merged(window: &mut Window, cx: &mut App) -> AnyView {
    let notice = Notice {
        detail: Some("Hold boats for late trains".into()),
        ..Notice::done("Merged #418", Origin::Forge)
    };
    Notices::post(notice, cx);
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

/// A push from the palette that takes a while.
fn pushing(window: &mut Window, cx: &mut App) -> AnyView {
    let notice = Notice {
        detail: Some("2 commits to origin/feat/command-palette".into()),
        ..Notice::working("Pushing", Origin::Git)
    };
    Notices::global(cx).update(cx, |notices, cx| notices.start(notice, cx));
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

/// A merge with nothing to bring in, and one that stopped in another project.
fn merges(window: &mut Window, cx: &mut App) -> AnyView {
    let notices = [
        (
            Severity::Neutral,
            "Nothing to merge",
            "feat/command-palette already has master",
        ),
        (
            Severity::Warning,
            "Merge stopped on conflicts",
            "3 files to settle in dotfiles",
        ),
    ];
    for (severity, title, detail) in notices {
        let notice = Notice {
            severity,
            detail: Some(Detail::plain(detail)),
            ..Notice::done(title, Origin::Git)
        };
        Notices::toast(notice, cx);
    }
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock_window::mock("notices", "toasting", |w, cx| window(false, w, cx)),
        mock_window::mock("notices", "list_open", |w, cx| window(true, w, cx)),
        mock_window::mock("notices", "git_too_old", git_too_old),
        mock_window::mock("notices", "merged", merged),
        mock_window::mock("notices", "pushing", pushing),
        mock_window::mock("notices", "merges", merges),
    ]
}
