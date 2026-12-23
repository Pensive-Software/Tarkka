use gpui::{App, Entity};
use model::Projects;

use super::{OpenProjects, list_branches_of};

/// Lists `projects`' branches in the setting, unless the app's projects are listed already, as a
/// mock opened in the running app finds them.
pub(crate) fn list_branches_unless_listed(projects: Entity<Projects>, cx: &mut App) {
    if !cx.has_global::<OpenProjects>() {
        list_branches_of(projects, cx);
    }
}
