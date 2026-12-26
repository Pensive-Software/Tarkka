//! What a project's Run button offers: the run configurations its project file shares, the user's
//! own, which their settings for the project keep as `[[run]]` tables, then the scripts in its
//! package.json. Settings lists them under Run, and edits the ones Tarkka saves.

mod view;

use std::sync::LazyLock;

use gpui::App;
use model::{PACKAGE_FILE, PackageFile, ProjectId, Projects, RunConfig, RunKind};
use settings::{AnySetting, Category, Control, Page, Scope, Setting, Settings, ShownWhen};
pub(crate) use view::{AskTrust, Moved, RunConfigsView, bind_keys};

use crate::project::base_branch::project_of;

pub(crate) static CATEGORY: Category =
    Category::new("Run", "What the Run button runs").project_only();

/// Its key can't start with `run`, which the user's settings for a project have a table by.
pub(crate) static PACKAGE_SCRIPTS: Setting<bool> = Setting {
    key: "package_json.scripts",
    name: "List package.json scripts",
    description: "The Run button lists the scripts in the package.json at the project's root",
    default: true,
    control: Control::Toggle,
};

/// [`PACKAGE_SCRIPTS`], listed only for a project with a package.json.
static LISTED_PACKAGE_SCRIPTS: LazyLock<ShownWhen<Setting<bool>>> = LazyLock::new(|| ShownWhen {
    setting: &PACKAGE_SCRIPTS,
    when: Box::new(|scope, cx| match project_of(scope, cx) {
        (Some(projects), Some(project)) => {
            *projects.package_file(project.id) != PackageFile::Missing
        }
        _ => false,
    }),
});

/// The table the user's settings for a project keep their own configurations in.
const LOCAL_TABLE: &str = "run";

pub(crate) fn declare_settings(cx: &mut App) {
    Settings::declare_project_table::<Vec<RunConfig>>(LOCAL_TABLE, cx);
    let scripts: [&'static dyn AnySetting; 1] = [&*LISTED_PACKAGE_SCRIPTS];
    Settings::declare(Page::new(&CATEGORY, PACKAGE_FILE), scripts, cx);
}

/// Makes `configs` the user's own for `project`. Returns false, saving nothing, while their file
/// for the project isn't valid TOML.
pub(crate) fn set_local(project: ProjectId, configs: &[RunConfig], cx: &mut App) -> bool {
    Settings::set_project_table(project, LOCAL_TABLE, &configs, cx)
}

/// Everything `project`'s Run button offers, in [`RunKind::ALL`]'s order.
pub(crate) fn run_configs(projects: &Projects, project: ProjectId, cx: &App) -> Vec<RunConfig> {
    let mut configs = saved_configs(projects, project, cx);
    if PACKAGE_SCRIPTS.get_in(Scope::Project(project), cx) {
        configs.extend_from_slice(projects.package_file(project).scripts());
    }
    configs
}

/// `project`'s configurations: its file's, then the user's own.
fn saved_configs(projects: &Projects, project: ProjectId, cx: &App) -> Vec<RunConfig> {
    let local = cx
        .try_global::<Settings>()
        .and_then(|settings| settings.project_table::<Vec<RunConfig>>(project, LOCAL_TABLE))
        .unwrap_or_default()
        .into_iter()
        .map(|config| RunConfig {
            kind: RunKind::Local,
            ..config
        });
    projects
        .run_configs(project)
        .iter()
        .cloned()
        .chain(local)
        .collect()
}

#[cfg(test)]
mod tests;
