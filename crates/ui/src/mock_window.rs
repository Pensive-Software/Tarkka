//! The window view mocks start from: Tarkka on the sample projects, set up as the app sets it up,
//! at the size of a maximized window on a 1080p screen.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, AppContext, Context, Entity, Window, div, prelude::*};
use mock::Mock;
use model::{
    Desktop, FileManager, LanguageServerBackend, ProjectId, Projects, Terminals,
    TrustedRepositories, fixtures,
};
use theme::ActiveTheme;

use crate::{project::Panel, root::Tarkka};

/// Opens `project` on its Changes panel. Declares every view's settings as the app does, so the
/// palette and Settings list the same settings in a mock as in the app.
pub(crate) fn tarkka(
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    tarkka_on(fixtures::projects(cx), project, window, cx)
}

pub(crate) fn tarkka_on(
    projects: Projects,
    project: Option<ProjectId>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Tarkka> {
    let projects = cx.new(|_| projects);
    on_changes(opened_with(projects, project, window, cx), cx)
}

/// Trusts no repository yet.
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

/// Opens `project` on the panel the app opens it on.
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
    declare_settings(&projects, cx);
    cx.new(|cx| Tarkka::new(projects, project, window, cx))
}

/// Terminals open with a sample shell.
pub(crate) fn set_terminals(cx: &mut App) {
    set_terminals_on(fixtures::FakePty::default(), cx);
}

pub(crate) fn set_terminals_on(shells: fixtures::FakePty, cx: &mut App) {
    let shells = Arc::new(shells);
    let terminals = cx.new(|_| Terminals::new(Some(shells)));
    Terminals::set_global(terminals, cx);
}

/// Puts the mock on a computer with a file manager, whose home folder is `~`.
pub(crate) fn set_file_manager(cx: &mut App) {
    cx.set_global(Desktop {
        home: Some("~".into()),
        file_manager: Some(FileManager::new("File Explorer", |_, _| {})),
        ..Desktop::default()
    });
}

/// The settings offer the branches of `projects` to pick from.
pub(crate) fn declare_settings(projects: &Entity<Projects>, cx: &mut App) {
    crate::declare_settings(cx);
    crate::languages::declare_settings(&fixtures::FakeLanguageServers.providers(), cx);
    crate::project::base_branch::list_branches_unless_listed(projects.clone(), cx);
}

/// Gives the part the font and the background a window gives it.
pub(crate) fn alone(draw: impl Fn(&App) -> AnyElement + 'static, cx: &mut App) -> AnyView {
    cx.new(|_| Alone(draw)).into()
}

struct Alone<F>(F);

impl<F: Fn(&App) -> AnyElement + 'static> Render for Alone<F> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .size_full()
            .bg(theme.colors.surface_app)
            .text_color(theme.colors.text)
            .font_family(theme.fonts.ui.clone())
            .child((self.0)(cx))
    }
}

fn on_changes(tarkka: Entity<Tarkka>, cx: &mut App) -> Entity<Tarkka> {
    if let Some(view) = tarkka.read(cx).project_view() {
        view.update(cx, |view, cx| view.show_panel(Panel::Changes, cx));
    }
    tarkka
}

/// Renders at 1920 × 1080, and the matrix renders it at other sizes too.
pub(crate) fn mock(
    subject: &'static str,
    name: &'static str,
    build: fn(&mut Window, &mut App) -> AnyView,
) -> Mock {
    fixed(subject, name, build).in_matrix()
}

/// The matrix leaves this mock out, because it sets its own density or zoom or isn't a screen
/// people use.
pub(crate) fn fixed(
    subject: &'static str,
    name: &'static str,
    build: fn(&mut Window, &mut App) -> AnyView,
) -> Mock {
    Mock::new(subject, name, build).size(1920., 1080.)
}

/// A scene the website runs live: one part of the app alone, with no way out of it to the rest.
pub(crate) fn website(name: &'static str, build: fn(&mut Window, &mut App) -> AnyView) -> Mock {
    fixed("website", name, build).size(1200., 640.)
}
