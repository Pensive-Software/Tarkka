//! The window view mocks start from: Tarkka on the sample projects, set up as the app sets it up,
//! at the size of a maximized window on a 1080p screen.

use gpui::{AnyView, App, AppContext, Entity, Window};
use mock::Mock;
use model::{LanguageServerBackend, ProjectId, Projects, TrustedRepositories, fixtures};

use crate::{project::Panel, root::Tarkka};

/// Tarkka on the sample projects with `project` open on its Changes panel, after declaring every
/// view's settings as the app does, so the palette and Settings list the same settings in a mock
/// as in the app.
pub(crate) fn tarkka(
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    tarkka_on(fixtures::projects(cx), project, window, cx)
}

/// [`tarkka`] on `projects`, a variation on the samples.
pub(crate) fn tarkka_on(
    projects: Projects,
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    let projects = cx.new(|_| projects);
    on_changes(opened_with(projects, project, window, cx), cx)
}

/// [`tarkka`] with no repository trusted yet.
pub(crate) fn untrusted(
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    let projects = fixtures::projects(cx);
    let projects = cx.new(|_| projects);
    let tarkka = on_changes(opened_with(projects.clone(), project, window, cx), cx);
    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(TrustedRepositories::default(), cx)
    });
    tarkka
}

/// [`tarkka_on`] with `project` on the panel the app opens it on.
pub(crate) fn opened_on(
    projects: Projects,
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    let projects = cx.new(|_| projects);
    opened_with(projects, project, window, cx)
}

#[expect(
    clippy::disallowed_methods,
    reason = "these mocks draw the whole window"
)]
fn opened_with(
    projects: Entity<Projects>,
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    crate::declare_settings(cx);
    crate::languages::declare_settings(&fixtures::FakeLanguageServers.providers(), cx);
    crate::project::base_branch::list_branches_unless_listed(projects.clone(), cx);
    cx.new(|cx| Tarkka::new(projects, project, window, cx))
}

fn on_changes(tarkka: Entity<Tarkka>, cx: &mut App) -> Entity<Tarkka> {
    if let Some(view) = tarkka.read(cx).project_view() {
        view.update(cx, |view, cx| view.show_panel(Panel::Changes, cx));
    }
    tarkka
}

/// A mock of a whole window, at 1920 × 1080, that the matrix also renders at other sizes.
pub(crate) fn mock(
    subject: &'static str,
    name: &'static str,
    build: fn(&mut Window, &mut App) -> AnyView,
) -> Mock {
    fixed(subject, name, build).in_matrix()
}

/// A mock of a whole window that the matrix leaves out, because it sets its own density or zoom
/// or isn't a screen people use.
pub(crate) fn fixed(
    subject: &'static str,
    name: &'static str,
    build: fn(&mut Window, &mut App) -> AnyView,
) -> Mock {
    Mock::new(subject, name, build).size(1920., 1080.)
}
