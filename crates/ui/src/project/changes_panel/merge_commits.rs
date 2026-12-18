//! The setting that leaves merge commits out of the Changes panel, which each project's changes
//! are read with.

use gpui::{App, Context, Entity};
use model::{ProjectId, Projects};
use settings::{AnySetting, Control, Page, Scope, Setting, Settings};

use crate::project::ProjectView;

static SHOW_MERGE_COMMITS: Setting<bool> = Setting {
    key: "show_merge_commits",
    name: "Show merge commits",
    description: "Off, the Changes panel lists the commits a merge brought in, without the merge",
    default: true,
    control: Control::Toggle,
};

pub(crate) fn declare_settings(cx: &mut App) {
    let page = Page::new(&crate::GIT, "Branches");
    Settings::declare(page, [&SHOW_MERGE_COMMITS as &dyn AnySetting], cx);
}

/// Reads each of `projects`' changes with or without merge commits, as the setting says for it,
/// from now on.
pub fn follow_merge_commits(projects: Entity<Projects>, cx: &mut App) {
    let apply = move |cx: &mut App| {
        let open: Vec<ProjectId> = projects.read(cx).projects.iter().map(|it| it.id).collect();
        for project in open {
            let shown = SHOW_MERGE_COMMITS.get_in(Scope::Project(project.0), cx);
            projects.update(cx, |projects, cx| {
                projects.set_merges_shown(project, shown, cx)
            });
        }
    };
    apply(cx);
    cx.observe_global::<Settings>(apply).detach();
}

impl ProjectView {
    /// Whether the timeline lists merge commits.
    pub(in crate::project) fn shows_merges(&self, cx: &Context<Self>) -> bool {
        SHOW_MERGE_COMMITS.get_in(self.scope(), cx)
    }
}
