//! Keeps the settings and theme globals in step with the config files, and saves the settings
//! changed in the app.

use std::{rc::Rc, sync::Arc};

use gpui::{App, AppContext, Entity};
use model::{
    ConfigBackend, ConfigEvent, ConfigFiles, Notice, Notices, Origin, PROJECT_THEMES, ProjectId,
    Projects, ProjectsEvent, Severity,
};
use settings::{Scope, SelectAction, Settings};
use theme::{ThemeCopy, UserThemes};

/// Loads the config files through `backend` and keeps them loaded. Call it after every crate has
/// declared its settings.
pub fn init(backend: Arc<dyn ConfigBackend>, projects: Entity<Projects>, cx: &mut App) {
    let files = cx.new(|_| ConfigFiles::new(backend));
    ConfigFiles::set_global(files.clone(), cx);
    cx.subscribe(&files, |files, event, cx| match event {
        ConfigEvent::SettingsRead => {
            let source = files.read(cx).settings.clone();
            // The settings observer builds the theme.
            let problems = Settings::load(&source, cx);
            warn("Setting ignored", problems, cx);
        }
        // Project files load once the projects they belong to are open, and `trust_sync`
        // loads the trusted repositories.
        ConfigEvent::ProjectsRead | ConfigEvent::TrustedRead => {}
        ConfigEvent::ThemesRead => {
            let files = files.read(cx);
            let themes: Vec<_> = files
                .themes
                .iter()
                .map(|theme| (theme.name.clone(), theme.text.clone()))
                .collect();
            let folder = files.themes_folder.clone();
            let problems = cx.default_global::<UserThemes>().load(themes, folder);
            warn("Theme problem", problems, cx);
            apply_theme(cx);
        }
    })
    .detach();
    cx.observe_global::<Settings>({
        let files = files.clone();
        move |cx| {
            let source = cx.global::<Settings>().source().to_string();
            files.update(cx, |files, cx| files.save_settings(source, cx));
            apply_theme(cx);
        }
    })
    .detach();
    let duplicate = SelectAction {
        icon: "copy",
        label: |scope, cx| format!("Duplicate {}", theme::theme_name(scope, cx)).into(),
        run: Rc::new({
            let (files, projects) = (files.clone(), projects.clone());
            move |scope, cx| duplicate_theme(scope, &files, &projects, cx)
        }),
    };
    Settings::add_action(theme::THEME.key, duplicate, cx);
    crate::project_files::init(files.clone(), projects.clone(), cx);
    crate::trust_sync::init(files.clone(), projects.clone(), cx);
    cx.subscribe(&projects, |projects, event, cx| match *event {
        ProjectsEvent::ThemesRead(project) => load_project_themes(project, &projects, cx),
        ProjectsEvent::TrustChanged => {}
    })
    .detach();
    files.update(cx, |files, cx| files.load(cx));
}

/// Saves a theme file that extends the theme `shown` uses, then uses it: where edits go, or in the
/// project whose theme it extends.
fn duplicate_theme(
    shown: Scope,
    files: &Entity<ConfigFiles>,
    projects: &Entity<Projects>,
    cx: &mut App,
) {
    let ThemeCopy {
        key,
        file,
        text,
        project,
    } = theme::copy_of_theme(shown, cx);
    let (scope, added) = match project {
        Some(project) => {
            let added = projects.update(cx, |projects, cx| {
                projects.add_theme(ProjectId(project), file, text, cx)
            });
            (Scope::Project(project), added)
        }
        None => {
            let added = files.update(cx, |files, cx| files.add_theme(file, text, cx));
            (cx.global::<Settings>().editing(), added)
        }
    };
    cx.spawn(async move |cx| {
        if added.await.is_ok() {
            cx.update(|cx| Settings::edit_in(scope, cx, |cx| theme::use_theme(&key, cx)));
        }
    })
    .detach();
}

/// Loads the themes `project` shares in its repository into the user's, for that project alone.
fn load_project_themes(id: ProjectId, projects: &Entity<Projects>, cx: &mut App) {
    let projects = projects.read(cx);
    let (Some(project), Some(themes)) = (projects.project(id), projects.themes(id)) else {
        return;
    };
    let name = project.name.clone();
    let themes: Vec<_> = themes
        .iter()
        .map(|theme| (theme.name.clone(), theme.text.clone()))
        .collect();
    let folder = project.repository.root.join(PROJECT_THEMES);
    let problems = cx
        .default_global::<UserThemes>()
        .load_project(id.0, name, themes, folder);
    warn("Theme problem", problems, cx);
    apply_theme(cx);
}

/// Installs the theme and density the settings ask for, and reports what went wrong.
fn apply_theme(cx: &mut App) {
    let problems = theme::apply(cx);
    warn("Theme problem", problems, cx);
    cx.refresh_windows();
}

/// One warning per problem, each with `title`. The same problem on a later load counts as a
/// repeat.
pub(crate) fn warn(title: &'static str, problems: impl IntoIterator<Item = String>, cx: &mut App) {
    for problem in problems {
        let notice = Notice {
            severity: Severity::Warning,
            origin: Origin::Config,
            title: title.into(),
            detail: Some(problem.into()),
        };
        Notices::post(notice, cx);
    }
}

#[cfg(test)]
mod tests;
