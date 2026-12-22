//! A project's run configurations: those its project file shares, then the user's own, which their
//! settings for the project keep as `[[run]]` tables. Settings lists and edits them under Run.

mod view;

use gpui::App;
use model::{ProjectId, Projects, RunConfig, RunKind};
use settings::{Category, Settings};
pub(crate) use view::{AskTrust, Moved, RunConfigsView, bind_keys};

/// Where Settings lists a project's run configurations.
pub(crate) static CATEGORY: Category =
    Category::new("Run", "What the Run button runs").project_only();

/// The table the user's settings for a project keep their own configurations in.
const LOCAL_TABLE: &str = "run";

pub(crate) fn declare_settings(cx: &mut App) {
    Settings::declare_project_table::<Vec<RunConfig>>(LOCAL_TABLE, cx);
}

/// Makes `configs` the user's own for `project`. Returns false, saving nothing, while their file
/// for the project isn't valid TOML.
pub(crate) fn set_local(project: ProjectId, configs: &[RunConfig], cx: &mut App) -> bool {
    Settings::set_project_table(project.0, LOCAL_TABLE, &configs, cx)
}

/// `project`'s configurations: its file's, then the user's own.
pub(crate) fn run_configs(projects: &Projects, project: ProjectId, cx: &App) -> Vec<RunConfig> {
    let local = cx
        .try_global::<Settings>()
        .and_then(|settings| settings.project_table::<Vec<RunConfig>>(project.0, LOCAL_TABLE))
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
