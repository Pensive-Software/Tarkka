//! What the palette lists for a query: the sections, their rows, and what each row does.

use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use components::{IconName, KeyHint, PaletteEntry};
use gpui::{ElementId, Keymap, SharedString};
use model::{Changes, Checkout, Desktop, Document, ProjectId, Projects, Work};
use settings::{AnySetting, ControlState};

use super::{
    Action, Confirm, ConfirmSecondary, CreateBranch, Keyword, NewRepository, Tab,
    commands::{Command, Listed, commands},
    items::{Candidate, project_item, rank},
    leaving::Leaving,
    lines,
    menu::{self, TitleMenu},
    merges,
    options::days_label,
    worktrees,
};
use crate::projects_folder::ProjectsFolder;

const BEST_MATCHES: usize = 6;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Everything the results depend on.
pub(crate) struct Query<'a> {
    pub projects: &'a Projects,
    /// The project open in this window, and the worktree of it shown.
    pub shown: Option<(ProjectId, &'a Path)>,
    /// The changes in the worktree shown, once they're read.
    pub changes: Option<&'a Arc<Changes>>,
    /// The uncommitted file the window shows.
    pub open_file: Option<&'a Path>,
    /// The file this window's editor shows.
    pub file: Option<&'a Document>,
    /// The folder the current project's new worktrees go in, when one is picked.
    pub worktree_parent: Option<&'a Path>,
    /// For paths, written from the home folder.
    pub desktop: &'a Desktop,
    pub tab: Tab,
    pub keyword: Option<&'a Keyword>,
    /// Rows deleted from the worktree list, while they fold shut.
    pub leaving: &'a [Leaving],
    /// The title bar menu the palette is shown as, which lists in place of a tab or keyword.
    pub menu: Option<TitleMenu>,
    pub text: &'a str,
    pub settings: &'a [SettingRow],
    /// How far back the Active tab looks.
    pub active_days: u32,
    /// The bindings, for the keys a row names.
    pub keymap: &'a Keymap,
    /// Where a clone goes unless another folder is picked.
    pub projects_folder: Option<&'a ProjectsFolder>,
}

impl Query<'_> {
    /// The project open in this window, if any.
    pub fn current(&self) -> Option<ProjectId> {
        self.shown.map(|(project, _)| project)
    }

    /// The keys bound to `action`, or none when nothing binds it.
    pub fn keys(&self, action: &dyn gpui::Action) -> Option<SharedString> {
        crate::shortcut::shortcut_in(self.keymap, action)
    }

    /// The worktree this window shows, if any.
    pub fn shown_worktree(&self) -> Option<&Path> {
        self.shown.map(|(_, worktree)| worktree)
    }

    /// The branch checked out in the worktree this window shows.
    pub fn branch(&self) -> Option<&SharedString> {
        let (project, worktree) = self.shown?;
        self.projects.branch(project, worktree)
    }

    /// A hint that the keys bound to `action` do `label`, unless nothing binds them.
    pub fn hint(
        &self,
        action: &dyn gpui::Action,
        label: impl Into<SharedString>,
    ) -> Option<KeyHint> {
        Some(KeyHint::new(self.keys(action)?, label))
    }
}

/// A setting, the category it's listed under, and what its control shows now.
pub(crate) struct SettingRow {
    pub section: &'static str,
    pub setting: &'static dyn AnySetting,
    pub state: ControlState,
}

pub(crate) struct Item {
    pub entry: PaletteEntry,
    pub action: Action,
    /// What Ctrl Enter does.
    pub secondary: Action,
    /// The keyword → applies.
    pub narrow: Option<Keyword>,
}

impl Item {
    /// The row of something deleted, folding shut as it leaves the list. It does nothing.
    pub fn leaving(entry: PaletteEntry, id: impl Into<ElementId>) -> Self {
        Self {
            entry: entry.hints([]).leaving(id),
            action: Action::None,
            secondary: Action::None,
            narrow: None,
        }
    }
}

pub(crate) struct Section {
    /// `None` for the commands that end a menu, under a rule.
    pub label: Option<SharedString>,
    pub aside: Option<SharedString>,
    pub items: Vec<Item>,
}

#[derive(Default)]
pub(crate) struct Results {
    pub empty: Option<(SharedString, SharedString)>,
    pub sections: Vec<Section>,
}

impl Results {
    pub fn into_items(self) -> impl Iterator<Item = Item> {
        self.sections.into_iter().flat_map(|section| section.items)
    }
}

pub(crate) fn results(query: &Query) -> Results {
    if let Some(menu) = query.menu {
        return menu::results(query, menu);
    }
    match (query.keyword, query.tab) {
        (Some(Keyword::Project(Some(id))), _) => in_project(query, *id),
        (Some(Keyword::Project(None)), _) => one_section(
            "Projects",
            rank(
                query,
                query.projects.recent().into_iter().map(Candidate::Project),
            ),
        ),
        (Some(Keyword::Setting), _) => setting_results(query),
        (Some(Keyword::Worktree), _) => worktrees::results(query),
        (Some(Keyword::Merge), _) => merges::results(query),
        (Some(Keyword::Stash), _) => stash_results(query),
        (Some(Keyword::Clone), _) => match clone_url(query.text) {
            Some(repo) => clone(query, repo),
            None => Results {
                empty: Some((
                    "Paste a repository's URL".into(),
                    "HTTPS or SSH, such as git@github.com:owner/name.git".into(),
                )),
                sections: Vec::new(),
            },
        },
        (Some(Keyword::New), _) => new_repository(query),
        (Some(Keyword::Line), _) => lines::results(query),
        (Some(Keyword::Branch), _) => Results {
            empty: None,
            sections: [
                section(
                    "Branches and worktrees",
                    rank(
                        query,
                        query
                            .projects
                            .work()
                            .into_iter()
                            .map(Candidate::WorkInProject),
                    ),
                ),
                section(
                    "Commands",
                    query
                        .current()
                        .and_then(|id| create_branch_row(query, id))
                        .into_iter()
                        .collect(),
                ),
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
        (None, Tab::All) if query.text.is_empty() => all_empty(query),
        (None, Tab::All) => match clone_url(query.text) {
            Some(repo) => clone(query, repo),
            None => all_search(query),
        },
        (None, Tab::Active) => active(query),
        (None, Tab::Commands) => commands_tab(query),
    }
}

/// No rows, and what to say in their place.
pub(super) fn empty(title: &str, detail: impl Into<SharedString>) -> Results {
    Results {
        empty: Some((title.to_string().into(), detail.into())),
        sections: Vec::new(),
    }
}

pub(super) fn one_section(label: &str, items: Vec<Item>) -> Results {
    Results {
        empty: None,
        sections: section(label, items).into_iter().collect(),
    }
}

/// A section, or nothing when it has no rows.
pub(super) fn section(label: &str, items: Vec<Item>) -> Option<Section> {
    (!items.is_empty()).then(|| Section {
        label: Some(label.to_string().into()),
        aside: None,
        items,
    })
}

fn all_empty(query: &Query) -> Results {
    let listed = |wanted| {
        available_commands(query)
            .into_iter()
            .filter(move |(listed, _)| *listed == wanted)
            .map(|(_, command)| Candidate::Command(command))
    };
    let sections = match query.current() {
        None => vec![
            section(
                "Recent",
                rank(
                    query,
                    query.projects.recent().into_iter().map(Candidate::Project),
                ),
            ),
            section("Start", rank(query, listed(Listed::Start))),
        ],
        Some(current) => {
            let mut projects = query.projects.recent();
            projects.sort_by_key(|project| project.id == current);
            vec![
                section(
                    "Projects",
                    rank(query, projects.into_iter().map(Candidate::Project)),
                ),
                section("Commands", rank(query, listed(Listed::Project))),
            ]
        }
    };
    Results {
        empty: None,
        sections: sections.into_iter().flatten().collect(),
    }
}

fn all_search(query: &Query) -> Results {
    let candidates = query
        .projects
        .recent()
        .into_iter()
        .map(Candidate::Project)
        .chain(
            query
                .projects
                .work()
                .into_iter()
                .map(Candidate::WorkInProject),
        )
        .chain(
            available_commands(query)
                .into_iter()
                .map(|(_, command)| Candidate::Command(command)),
        )
        .chain(query.settings.iter().map(Candidate::Setting));
    let mut best = rank(query, candidates);
    best.truncate(BEST_MATCHES);
    let narrow = |keyword: Keyword, detail: &str| Item {
        entry: PaletteEntry::new(format!("{} {}", keyword.prefix(), query.text))
            .icon(IconName::Search)
            .code()
            .detail(detail.to_string()),
        action: Action::Narrow(keyword),
        secondary: Action::None,
        narrow: None,
    };
    let mut narrow_to = vec![
        narrow(Keyword::Branch, "Branches and worktrees"),
        narrow(Keyword::Project(None), "Projects"),
        narrow(Keyword::Setting, "Settings"),
    ];
    // Stashes are the shown project's.
    if query.shown.is_some() {
        narrow_to.push(narrow(Keyword::Stash, "Stashes"));
    }
    Results {
        empty: best.is_empty().then(|| {
            (
                format!("Nothing matches \"{}\"", query.text).into(),
                "Searched projects, branches, worktrees, commands and settings".into(),
            )
        }),
        sections: [
            section("Best matches", best),
            section("Narrow to", narrow_to),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

fn in_project(query: &Query, id: ProjectId) -> Results {
    let name = query
        .projects
        .project(id)
        .map(|project| project.name.clone())
        .unwrap_or_default();
    let work = query
        .projects
        .work()
        .into_iter()
        .filter(|work| work.project == id)
        .map(Candidate::WorkAtPath);
    let matches = rank(query, work);
    let create = create_branch_row(query, id);

    if matches.is_empty() && !query.text.is_empty() {
        let search_everywhere = Item {
            entry: PaletteEntry::new(format!("Search every project for \"{}\"", query.text))
                .icon(IconName::Search)
                .hints(query.hint(&Confirm, "Search")),
            action: Action::ClearKeyword,
            secondary: Action::None,
            narrow: None,
        };
        return Results {
            empty: Some((
                format!("Nothing in {name} matches \"{}\"", query.text).into(),
                "Searched branches and worktrees".into(),
            )),
            sections: section(
                "Try",
                [search_everywhere].into_iter().chain(create).collect(),
            )
            .into_iter()
            .collect(),
        };
    }
    Results {
        empty: None,
        sections: [
            section(&format!("Branches and worktrees in {name}"), matches),
            section("Commands", create.into_iter().collect()),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

/// The row that starts a branch named after the query in project `id`, once there's a query.
fn create_branch_row(query: &Query, id: ProjectId) -> Option<Item> {
    let project = query.projects.project(id)?;
    (!query.text.is_empty()).then(|| Item {
        entry: kbd(
            PaletteEntry::new(format!("Create branch {} in {}", query.text, project.name))
                .icon(IconName::Plus),
            query.keys(&CreateBranch),
        ),
        action: Action::CheckOut {
            project: id,
            checkout: Checkout::New(query.text.to_owned().into()),
        },
        secondary: Action::None,
        narrow: None,
    })
}

fn setting_results(query: &Query) -> Results {
    let mut sections: Vec<(&str, Vec<Candidate>)> = Vec::new();
    for row in query.settings {
        let section = row.section;
        match sections.iter_mut().find(|(label, _)| *label == section) {
            Some((_, rows)) => rows.push(Candidate::Setting(row)),
            None => sections.push((section, vec![Candidate::Setting(row)])),
        }
    }
    let sections: Vec<Section> = sections
        .into_iter()
        .filter_map(|(label, rows)| section(label, rank(query, rows)))
        .collect();
    Results {
        empty: sections.is_empty().then(|| {
            (
                format!("No setting matches \"{}\"", query.text).into(),
                "Searched every setting".into(),
            )
        }),
        sections,
    }
}

/// The stashes made on the branch this window shows, then the other branches', each newest first.
fn stash_results(query: &Query) -> Results {
    let stashes = query.changes;
    let stashes = stashes.map_or(&[][..], |changes| &changes.stashes);
    let branch = query.branch();
    let (here, elsewhere): (Vec<_>, Vec<_>) = stashes
        .iter()
        .partition(|stash| branch.is_some() && stash.branch.as_ref() == branch);
    let here_count = here.len();
    let here = rank(query, here.into_iter().map(Candidate::StashHere));
    let elsewhere = rank(query, elsewhere.into_iter().map(Candidate::StashElsewhere));
    let mut sections: Vec<Section> = [
        section(&format!("On {}", branch.cloned().unwrap_or_default()), here),
        section("Other branches", elsewhere),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(first) = sections.first_mut().filter(|_| query.text.is_empty()) {
        first.aside = (here_count > 0).then(|| here_count.to_string().into());
    }
    Results {
        empty: sections.is_empty().then(|| {
            if query.text.is_empty() {
                (
                    "No stashes".into(),
                    "Stash changes saves your uncommitted work here".into(),
                )
            } else {
                (
                    format!("No stash matches \"{}\"", query.text).into(),
                    "Searched every stash".into(),
                )
            }
        }),
        sections,
    }
}

/// "this week" for the default of 7 days.
fn within(days: u32) -> String {
    match days {
        1 => "today".into(),
        7 => "this week".into(),
        days => format!("in the last {}", days_label(days)),
    }
}

fn active(query: &Query) -> Results {
    let days = query.active_days;
    let work = query.projects.active(DAY * days);
    let total = work.len();
    let projects = {
        let mut ids: Vec<_> = work.iter().map(|work| work.project).collect();
        ids.sort_by_key(|id| id.0);
        ids.dedup();
        ids.len()
    };
    let age = |work: &Work| {
        query
            .projects
            .now()
            .duration_since(work.last_change)
            .ok()
            .unwrap_or_default()
    };
    // Active keeps work up to `days` old, so Earlier only shows when that's longer than a week.
    let group = |work: &Work| match age(work) {
        age if age < Duration::from_secs(60 * 60) => 0,
        age if age < DAY => 1,
        age if age < DAY * 7 || days <= 7 => 2,
        _ => 3,
    };
    let mut sections: Vec<Section> = ["Last hour", "Today", "This week", "Earlier"]
        .into_iter()
        .enumerate()
        .filter_map(|(index, label)| {
            let work = work
                .iter()
                .filter(|work| group(work) == index)
                .cloned()
                .map(Candidate::WorkInProject);
            section(label, rank(query, work))
        })
        .collect();
    if let Some(first) = sections.first_mut().filter(|_| query.text.is_empty()) {
        first.aside = Some(format!("{total} across {projects} projects").into());
    }
    Results {
        empty: sections.is_empty().then(|| {
            if query.text.is_empty() {
                (
                    format!("Nothing changed {}", within(days)).into(),
                    "Worktrees and branches show here when they change".into(),
                )
            } else {
                (
                    format!("No recent work matches \"{}\"", query.text).into(),
                    format!("Searched work from the last {}", days_label(days)).into(),
                )
            }
        }),
        sections,
    }
}

fn commands_tab(query: &Query) -> Results {
    let mut groups: Vec<(&str, Vec<Candidate>)> = Vec::new();
    for (listed, command) in available_commands(query) {
        if listed == Listed::Searched && query.text.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(group, _)| *group == command.group) {
            Some((_, commands)) => commands.push(Candidate::Command(command)),
            None => groups.push((command.group, vec![Candidate::Command(command)])),
        }
    }
    Results {
        empty: None,
        sections: groups
            .into_iter()
            .filter_map(|(group, commands)| section(group, rank(query, commands)))
            .collect(),
    }
}

/// A row that makes a repository named for the query, or why the query can't name one.
fn new_repository(query: &Query) -> Results {
    let name = query.text.trim();
    let into = |name: &str| match query.projects_folder {
        Some(folder) => format!("in {}/{name}", folder.shown),
        None => "in a folder you pick".into(),
    };
    if name.is_empty() {
        let detail = match query.projects_folder {
            Some(folder) => format!("Tarkka makes a folder with that name in {}", folder.shown),
            None => "Tarkka makes a folder with that name in one you pick".into(),
        };
        return empty("Name the new repository", detail);
    }
    // One plain folder name, which rules out . and .., and a drive such as C: on Windows. A \\
    // separates folders on Windows, so it's refused everywhere for the same name to work there.
    let mut parts = Path::new(name).components();
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    );
    if !plain || name.contains(['/', '\\', ':']) {
        return empty(
            "That can't be a folder's name",
            "A name can't be . or .., or have /, \\ or : in it",
        );
    }
    let request = |into: Option<PathBuf>| {
        Action::MakeRepository(NewRepository {
            url: None,
            name: name.to_string(),
            into,
        })
    };
    let create = Item {
        entry: PaletteEntry::new(format!("Create {name}"))
            .icon(IconName::Plus)
            .detail(into(name))
            .hints(
                [
                    query.hint(&Confirm, "Create"),
                    query.hint(&ConfirmSecondary, "Create in…"),
                ]
                .into_iter()
                .flatten(),
            ),
        action: request(query.projects_folder.map(|folder| folder.path.clone())),
        secondary: request(None),
        narrow: None,
    };
    one_section("New repository", vec![create])
}

fn clone(query: &Query, repo: Repo) -> Results {
    let detail = match query.projects_folder {
        Some(folder) => format!("into {}/{}", folder.shown, repo.name),
        None => "into a folder you pick".into(),
    };
    let request = |into: Option<PathBuf>| {
        Action::MakeRepository(NewRepository {
            url: Some(repo.url.clone()),
            name: repo.name.clone(),
            into,
        })
    };
    let clone = Item {
        entry: PaletteEntry::new(format!("Clone {}", repo.path))
            .icon(IconName::Download)
            .detail(detail)
            .hints(
                [
                    query.hint(&Confirm, "Clone"),
                    query.hint(&ConfirmSecondary, "Clone into…"),
                ]
                .into_iter()
                .flatten(),
            ),
        action: request(query.projects_folder.map(|folder| folder.path.clone())),
        secondary: request(None),
        narrow: None,
    };
    let on_disk = query
        .projects
        .recent()
        .into_iter()
        .filter(|project| project.name == repo.name)
        .map(|project| project_item(query, project, Vec::new()))
        .collect();
    Results {
        empty: None,
        sections: [
            section("Clone", vec![clone]),
            section("Already on disk", on_disk),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

fn available_commands(query: &Query) -> Vec<(Listed, Command)> {
    commands(
        query.branch(),
        query.changes.map(|changes| &**changes),
        query.open_file,
        query.keymap,
    )
}

/// `entry` showing `keys` at its end, when there are some.
pub(super) fn kbd(entry: PaletteEntry, keys: Option<SharedString>) -> PaletteEntry {
    match keys {
        Some(keys) => entry.kbd(keys),
        None => entry,
    }
}

/// A repository named by a pasted clone URL.
struct Repo {
    /// The URL to clone, without a query or fragment a browser added.
    url: String,
    /// `owner/name`
    path: String,
    name: String,
}

/// The repository `text` clones, unless it's a page about one, such as a branch or a pull
/// request, which would name the wrong folder.
fn clone_url(text: &str) -> Option<Repo> {
    let text = text.trim();
    let text = text.split(['?', '#']).next().unwrap_or_default();
    let rest = ["https://", "http://", "ssh://"]
        .iter()
        .find_map(|scheme| text.strip_prefix(scheme))
        .and_then(|rest| rest.split_once('/').map(|(_, path)| path))
        .or_else(|| {
            text.strip_prefix("git@")
                .and_then(|rest| rest.split_once(':').map(|(_, path)| path))
        })?;
    let path = rest.trim_end_matches('/').trim_end_matches(".git");
    let page = ["tree", "blob", "pull", "commit", "issues", "-"];
    if path.split('/').any(|segment| page.contains(&segment)) {
        return None;
    }
    let mut segments = path.rsplit('/');
    let name = segments.next().filter(|name| !name.is_empty())?;
    let owner = segments.next().filter(|owner| !owner.is_empty())?;
    Some(Repo {
        url: text.to_string(),
        path: format!("{owner}/{name}"),
        name: name.to_string(),
    })
}

#[cfg(test)]
mod tests;
