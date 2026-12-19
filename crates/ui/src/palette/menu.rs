//! What each of the title bar's menus lists: a few recent rows until something is typed, then
//! everything that matches, and under a rule the command that goes on from there.

use components::{IconName, PaletteEntry};
use gpui::SharedString;
use model::{Checkout, Project, WorkKind};
use theme::{Dp, dp};

use super::{
    Action, CreateBranch, Keyword,
    items::{Candidate, rank, remote_only},
    results::{Item, Query, Results, Section, kbd, section},
    worktrees,
};
use crate::{age::age, root::OpenFolder};

/// How many local branches, and how many remote ones, show before anything is typed.
const RECENT_BRANCHES: usize = 4;
/// How many projects show before anything is typed.
const RECENT_PROJECTS: usize = 8;

/// A menu the palette shows under a part of the title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleMenu {
    /// The projects, to show one here.
    Project,
    /// The branches of the window's project, to check one out here.
    Branch,
    /// The worktrees of the window's project, to show one here or delete it.
    Worktrees,
}

impl TitleMenu {
    pub(super) fn placeholder(self) -> &'static str {
        match self {
            Self::Project => "Search projects",
            Self::Branch => "Search branches",
            Self::Worktrees => "Search worktrees",
        }
    }

    /// Each is as wide as its rows need. A worktree's has its folder and the most marks, so
    /// its menu is as wide as the palette, whose list it is.
    pub(super) fn width(self) -> Dp {
        match self {
            Self::Project => dp(470.),
            Self::Branch => dp(460.),
            Self::Worktrees => dp(576.),
        }
    }
}

pub(super) fn results(query: &Query, menu: TitleMenu) -> Results {
    let project = query.current().and_then(|id| query.projects.project(id));
    match (menu, project) {
        (TitleMenu::Project, _) => projects(query),
        (TitleMenu::Branch, Some(project)) => branches(query, project),
        (TitleMenu::Worktrees, Some(project)) => {
            let new = Action::Narrow(Keyword::Worktree);
            listed(
                query,
                [worktrees::listed(query, project)],
                Some(command(query, "New worktree…", None, new)),
                ("worktree", "Searched branch names and folders"),
            )
        }
        (TitleMenu::Branch | TitleMenu::Worktrees, None) => Results::default(),
    }
}

/// The window's project, then the ones opened last.
fn projects(query: &Query) -> Results {
    let mut projects = query.projects.recent();
    projects.sort_by_key(|project| Some(project.id) != query.current());
    if query.text.is_empty() {
        projects.truncate(RECENT_PROJECTS);
    }
    let rows = rank(query, projects.into_iter().map(Candidate::Project));
    let open = command(query, "Open folder…", Some(&OpenFolder), Action::OpenFolder);
    listed(
        query,
        [section("Projects", rows)],
        Some(open),
        ("project", "Searched every project"),
    )
}

/// Before anything is typed: the newest few local branches no worktree has and then the base,
/// since that's the one most switched to, and the newest few remote branches with no local one.
/// Typing searches every branch and worktree of the project. A branch another worktree has shows
/// as that worktree, since Git won't check it out twice.
fn branches(query: &Query, project: &Project) -> Results {
    let work = query.projects.work().into_iter();
    let mut work: Vec<_> = work.filter(|work| work.project == project.id).collect();
    let mut remote = remote_only(&project.repository);
    remote.sort_by_key(|branch| std::cmp::Reverse(branch.last_commit));
    let name = query.text.trim();
    let typed = !name.is_empty();
    if !typed {
        let base = query.changes.and_then(|changes| changes.base.as_ref());
        let base = base.and_then(|base| work.iter().position(|work| work.name == base.branch));
        let base = base.map(|at| work.remove(at));
        let base = base.filter(|base| Some(&base.name) != query.branch());
        work.retain(|work| work.kind == WorkKind::Branch);
        work.truncate(RECENT_BRANCHES);
        work.extend(base);
        remote.truncate(RECENT_BRANCHES);
    }
    let local = rank(query, work.into_iter().map(Candidate::WorkAtPath));
    let remote = remote.into_iter();
    let remote = remote.map(|branch| Candidate::RemoteBranch(project.id, branch));
    let mut remote = section("Remote", rank(query, remote));
    let fetched = query.projects.fetched(project.id).filter(|_| !typed);
    if let (Some(remote), Some(fetched)) = (&mut remote, fetched) {
        let ago = age(query.projects.now(), fetched);
        remote.aside = Some(format!("Fetched {ago} ago").into());
    }
    let repository = &project.repository;
    let taken = repository.branches.iter().any(|it| it.name == name)
        || repository.checked_out(name).is_some();
    let command = match typed {
        false => Some(command(
            query,
            "New branch…",
            None,
            Action::Narrow(Keyword::Branch),
        )),
        true => (!taken).then(|| {
            let create = Action::CheckOut {
                project: project.id,
                checkout: Checkout::New(name.to_owned().into()),
            };
            let label = format!("Create branch {name}");
            command(query, label, Some(&CreateBranch), create)
        }),
    };
    let local = match typed {
        false => section("Local", local),
        true => section(
            &format!("Branches and worktrees in {}", project.name),
            local,
        ),
    };
    listed(
        query,
        [local, remote],
        command,
        ("branch", "Searched local and remote branches"),
    )
}

/// The sections that have rows, then `command` under a rule. With something typed that no row
/// matches, it says that no `what` does and where it `searched`.
fn listed(
    query: &Query,
    sections: impl IntoIterator<Item = Option<Section>>,
    command: Option<Item>,
    (what, searched): (&str, &str),
) -> Results {
    let mut sections: Vec<Section> = sections.into_iter().flatten().collect();
    let name = query.text.trim();
    let empty = (sections.is_empty() && !name.is_empty()).then(|| {
        (
            format!("No {what} matches \"{name}\"").into(),
            searched.into(),
        )
    });
    sections.extend(command.map(|command| Section {
        label: None,
        aside: None,
        items: vec![command],
    }));
    Results { empty, sections }
}

/// A row under the rule, naming the keys bound to `keys`.
fn command(
    query: &Query,
    name: impl Into<SharedString>,
    keys: Option<&dyn gpui::Action>,
    action: Action,
) -> Item {
    let entry = PaletteEntry::new(name).icon(IconName::Plus);
    Item {
        entry: kbd(entry, keys.and_then(|keys| query.keys(keys))),
        action,
        secondary: Action::None,
        narrow: None,
    }
}

#[cfg(test)]
mod tests;
