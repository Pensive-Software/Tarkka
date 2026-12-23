//! What the `worktree:` keyword lists: the project's worktrees, the branches a new worktree can
//! check out, and where a new branch named after the query can start.

use std::{ops::Range, path::PathBuf};

use components::{IconName, KeyHint, PaletteEntry, TrailingText};
use gpui::SharedString;
use model::{Branch, Checkout, Head, Project, ProjectId, Worktree};

use super::{
    Action, Confirm, ConfirmSecondary, CreateBranch, DeleteRow,
    deletion::Deletion,
    items::{Candidate, ListedBranch, branch_entry, open_hints, rank, remote_only, upstream_marks},
    results::{Item, Query, Results, Section, kbd, section},
};
use crate::age::age;

/// A worktree of the window's project, with its path as the row shows it.
pub(super) struct ListedWorktree<'a> {
    project: &'a Project,
    worktree: &'a Worktree,
    name: SharedString,
    path: SharedString,
    /// Deleted, and folding shut.
    leaving: bool,
}

impl ListedWorktree<'_> {
    pub fn label(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Enter shows the worktree, as it does in every list. Its marks say whether a rebase is left
    /// to finish, and what deleting it would cost: its uncommitted files, the commits only its
    /// detached head has, what its upstream lacks, and whether the base has it all.
    pub fn item(self, query: &Query, matches: Vec<Range<usize>>) -> Item {
        let (project, worktree) = (self.project.id, self.worktree);
        let main = worktree.path == self.project.repository.root;
        let icon = match main {
            true => IconName::GitBranch,
            false => IconName::FolderGit2,
        };
        let open = |new_window| Action::Open {
            project,
            worktree: (!main).then(|| worktree.path.clone()),
            new_window,
        };
        let marks = match query.shown_worktree() == Some(&worktree.path) {
            true => vec![TrailingText::new("This window")],
            false => self.marks(query),
        };
        let leaving = format!("leaving-{}", self.path);
        let entry = PaletteEntry::new(self.name)
            .icon(icon)
            .code()
            .matches(matches)
            .detail(self.path);
        let deletable = Deletion::of(query.projects, query.shown, &open(false)).is_some();
        let delete = query.hint(&DeleteRow, "Delete").filter(|_| deletable);
        let entry = marks
            .into_iter()
            .fold(entry, PaletteEntry::trailing)
            .when(age(query.projects.now(), worktree.last_change))
            .hints(open_hints(query, "Switch").into_iter().chain(delete));
        if self.leaving {
            return Item::leaving(entry, leaving);
        }
        Item {
            entry,
            action: open(false),
            secondary: open(true),
            narrow: None,
        }
    }

    fn marks(&self, query: &Query) -> Vec<TrailingText> {
        let rebasing = matches!(self.worktree.head, Head::Rebasing(_));
        let rebasing = rebasing.then(|| TrailingText::new("Rebasing"));
        let uncommitted = (self.worktree.uncommitted > 0).then(|| {
            TrailingText::new(format!("{} uncommitted", self.worktree.uncommitted))
                .color(|colors| colors.diff_modified)
        });
        let only_here = match self.worktree.commits_only_here {
            0 => None,
            1 => Some("1 commit only here".to_owned()),
            commits => Some(format!("{commits} commits only here")),
        };
        let only_here = only_here
            .map(|only_here| TrailingText::new(only_here).color(|colors| colors.diff_modified));
        let name = self.worktree.head.branch();
        let mut branches = self.project.repository.branches.iter();
        let branch = name.and_then(|name| branches.find(|it| &it.name == name));
        let upstream = branch.map(|branch| upstream_marks(query, self.project.id, branch));
        let merged = name.and_then(|name| merged_mark(query, self.project.id, name));
        rebasing
            .into_iter()
            .chain(uncommitted)
            .chain(only_here)
            .chain(upstream.into_iter().flatten())
            .chain(merged)
            .collect()
    }
}

/// A branch with no worktree, local or on a remote, and the folder its worktree would get.
pub(super) struct FreeBranch<'a> {
    project: ProjectId,
    branch: ListedBranch<'a>,
    folder: PathBuf,
    moving: Option<Moving>,
}

/// A local branch row on its way out of the list or into it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Moving {
    /// Deleted, and folding shut.
    Leaving,
    /// Left behind by the deleted worktree folding shut above it.
    Arriving,
}

impl FreeBranch<'_> {
    pub fn label(&self) -> &str {
        self.branch.label()
    }

    pub fn item(self, query: &Query, matches: Vec<Range<usize>>) -> Item {
        let checkout = self.branch.checkout();
        let merged = match self.branch {
            ListedBranch::Local(branch) => merged_mark(query, self.project, &branch.name),
            ListedBranch::Remote(_) => None,
        };
        let entry = branch_entry(query, self.project, self.branch, matches)
            .detail(query.desktop.shown(&self.folder));
        let entry = merged.into_iter().fold(entry, PaletteEntry::trailing);
        let id = format!("branch-{}", self.branch.label());
        let item = add(entry, query, self.project, self.folder, checkout);
        match self.moving {
            None => item,
            Some(Moving::Leaving) => Item::leaving(item.entry, format!("leaving-{id}")),
            Some(Moving::Arriving) => Item {
                entry: item.entry.arriving(format!("arriving-{id}")),
                ..item
            },
        }
    }
}

/// A check and "Merged" once the base is known to have every commit of `branch`.
fn merged_mark(query: &Query, project: ProjectId, branch: &str) -> Option<TrailingText> {
    let unmerged = query.projects.unmerged(project)?;
    let merged = unmerged.is_merged(branch) && !unmerged.is_base(branch);
    merged.then(|| {
        TrailingText::new("Merged")
            .icon(IconName::Check)
            .color(|colors| colors.diff_added)
    })
}

pub(super) fn results(query: &Query) -> Results {
    let Some(project) = query.current().and_then(|id| query.projects.project(id)) else {
        return Results {
            empty: Some((
                "No project is open".into(),
                "Open one to see its worktrees".into(),
            )),
            sections: Vec::new(),
        };
    };
    let (local, remote) = free_branches(query, project);
    let sections: Vec<Section> = [
        listed(query, project),
        section(
            "Branches without a worktree",
            rank(query, local.into_iter().map(Candidate::FreeBranch)),
        ),
        section(
            "Remote branches",
            rank(query, remote.into_iter().map(Candidate::FreeBranch)),
        ),
        section(
            &format!("Create worktree {}", query.text),
            create_rows(query, project),
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    Results {
        empty: sections.is_empty().then(|| nothing_listed(query)),
        sections,
    }
}

/// The project's worktrees that match the query, under the base their branches are compared with.
pub(super) fn listed(query: &Query, project: &Project) -> Option<Section> {
    let worktrees = worktrees(query, project);
    let mut listed = section(
        &format!("Worktrees in {}", project.name),
        rank(query, worktrees.into_iter().map(Candidate::Worktree)),
    );
    let base = query.projects.unmerged(project.id);
    let base = base.and_then(|unmerged| unmerged.base.as_ref());
    if let Some(listed) = &mut listed {
        listed.aside = base.map(|base| format!("Compared with {base}").into());
    }
    listed
}

/// Why there's nothing to list: nothing matches, or the repository is bare and empty.
fn nothing_listed(query: &Query) -> (SharedString, SharedString) {
    match query.text.trim() {
        "" => (
            "No worktrees yet".into(),
            "Type a name to start a new branch in its own worktree".into(),
        ),
        name => (
            format!("No worktree or branch matches \"{name}\"").into(),
            "Searched worktrees, and local and remote branches".into(),
        ),
    }
}

/// The project's worktrees, the one this window shows first and then the newest change first. A
/// deleted one stays where it was while it folds shut.
fn worktrees<'a>(query: &Query<'a>, project: &'a Project) -> Vec<ListedWorktree<'a>> {
    let listed = project.repository.worktrees.iter().map(|it| (it, false));
    let leaving = query.leaving.iter().filter_map(|it| it.worktree(project));
    let mut worktrees: Vec<_> = listed.chain(leaving.map(|it| (it, true))).collect();
    worktrees.sort_by_key(|(worktree, _)| {
        let shown = query.shown_worktree() == Some(&worktree.path);
        (!shown, std::cmp::Reverse(worktree.last_change))
    });
    let listed = worktrees
        .into_iter()
        .map(|(worktree, leaving)| ListedWorktree {
            project,
            worktree,
            name: worktree.head.name(),
            path: query.desktop.shown(&worktree.path),
            leaving,
        });
    listed.collect()
}

/// The local branches no worktree has checked out, then the remote branches with no local branch
/// of their name. A deleted branch stays where it was while it folds shut, and one a deleted
/// worktree leaves behind opens into the list.
fn free_branches<'a>(
    query: &Query<'a>,
    project: &'a Project,
) -> (Vec<FreeBranch<'a>>, Vec<FreeBranch<'a>>) {
    let repository = &project.repository;
    let free = |branch: ListedBranch<'a>, moving| FreeBranch {
        project: project.id,
        branch,
        folder: repository.worktree_folder(branch.local_name(), query.worktree_parent),
        moving,
    };
    let left_behind: Vec<&str> = (query.leaving.iter())
        .filter_map(|it| it.left_behind(project))
        .collect();
    let arriving = |branch: &Branch| {
        let arriving = left_behind.contains(&branch.name.as_ref());
        arriving.then_some(Moving::Arriving)
    };
    let mut local: Vec<(&Branch, Option<Moving>)> = (repository.branches.iter())
        .map(|branch| (branch, arriving(branch)))
        .collect();
    for (branch, at) in query.leaving.iter().filter_map(|it| it.branch(project)) {
        local.insert(at.min(local.len()), (branch, Some(Moving::Leaving)));
    }
    let local = local
        .into_iter()
        .filter(|(branch, _)| repository.checked_out(&branch.name).is_none())
        .map(|(branch, moving)| free(ListedBranch::Local(branch), moving));
    let remote = remote_only(repository).into_iter();
    let remote = remote.map(|branch| free(ListedBranch::Remote(branch), None));
    (local.collect(), remote.collect())
}

/// Once the query names a branch the project doesn't have: one row starting it on the branch this
/// window shows, unless its head is detached, and one starting it from the base branch.
fn create_rows(query: &Query, project: &Project) -> Vec<Item> {
    let name = query.text.trim();
    let repository = &project.repository;
    let taken = repository.branches.iter().any(|it| it.name == name);
    if name.is_empty() || taken || repository.checked_out(name).is_some() {
        return Vec::new();
    }
    let folder = project
        .repository
        .worktree_folder(name, query.worktree_parent);
    let mut rows = Vec::new();
    if let Some(here) = query.branch() {
        let from_here = PaletteEntry::new("From this branch")
            .icon(IconName::Plus)
            .detail(here.clone());
        rows.push(add(
            kbd(from_here, query.keys(&CreateBranch)),
            query,
            project.id,
            folder.clone(),
            Checkout::New(name.to_owned().into()),
        ));
    }
    let changes = query.changes;
    let base = changes.and_then(|changes| {
        let remote = changes.upstream.as_ref().map(|it| it.remote.as_ref());
        let base = changes.base.as_ref()?;
        project.repository.base_start(&base.branch, remote)
    });
    if let Some(start) = base {
        let from_base = PaletteEntry::new("From the base branch")
            .icon(IconName::Plus)
            .detail(start.clone());
        let checkout = Checkout::NewFrom {
            branch: name.to_owned().into(),
            start,
        };
        rows.push(add(from_base, query, project.id, folder, checkout));
    }
    rows
}

/// A row adding a worktree at `folder` that checks out `checkout`, here or in a new window. A
/// local branch's row also names the keys that delete the branch.
fn add(
    entry: PaletteEntry,
    query: &Query,
    project: ProjectId,
    folder: PathBuf,
    checkout: Checkout,
) -> Item {
    let action = |new_window| Action::AddWorktree {
        project,
        folder: folder.clone(),
        checkout: checkout.clone(),
        new_window,
    };
    let deletable = Deletion::of(query.projects, query.shown, &action(false)).is_some();
    let hints: [Option<KeyHint>; 3] = [
        query.hint(&Confirm, "Create"),
        query.hint(&ConfirmSecondary, "New window"),
        query.hint(&DeleteRow, "Delete").filter(|_| deletable),
    ];
    Item {
        entry: entry.hints(hints.into_iter().flatten()),
        action: action(false),
        secondary: action(true),
        narrow: None,
    }
}
