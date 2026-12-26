use std::{path::Path, sync::Arc};

use gpui::{App, AppContext as _};
use model::{
    GitBackend as _, Projects, Trust,
    fixtures::{self, FakeGit, HARBOR},
};

use super::*;
use crate::palette::Tab;

const ROOT: &str = "~/code/harbor";

/// What `menu` lists in harbor's window with `text` typed. The rule has no name.
fn listed(
    projects: &Projects,
    cx: &App,
    menu: TitleMenu,
    text: &str,
) -> Vec<(Option<String>, Vec<Action>)> {
    let results = results(&query(projects, cx, menu, text), menu);
    let sections = results.sections.into_iter();
    let rows = |section: Section| section.items.into_iter().map(|item| item.action).collect();
    sections
        .map(|section| {
            (
                section.label.as_ref().map(|it| it.to_string()),
                rows(section),
            )
        })
        .collect()
}

fn query<'a>(projects: &'a Projects, cx: &'a App, menu: TitleMenu, text: &'a str) -> Query<'a> {
    let root = Path::new(ROOT);
    Query {
        projects,
        shown: Some((HARBOR, root)),
        changes: projects.changes(root, cx),
        open_file: None,
        file: None,
        worktree_parent: None,
        desktop: Box::leak(Box::default()),
        tab: Tab::All,
        keyword: None,
        leaving: &[],
        menu: Some(menu),
        text,
        settings: &[],
        active_days: 7,
        keymap: Box::leak(Box::default()),
        projects_folder: None,
    }
}

fn switch(branch: &str) -> Action {
    Action::Emit(PaletteEvent::CheckOut {
        project: HARBOR,
        checkout: Checkout::Existing(branch.to_owned().into()),
    })
}

fn track(remote: &str, branch: &str) -> Action {
    Action::Emit(PaletteEvent::CheckOut {
        project: HARBOR,
        checkout: Checkout::Track {
            branch: branch.to_owned().into(),
            upstream: format!("{remote}/{branch}").into(),
        },
    })
}

fn show(worktree: Option<&str>) -> Action {
    Action::Emit(PaletteEvent::Open {
        project: HARBOR,
        worktree: worktree.map(Into::into),
        new_window: false,
    })
}

#[gpui::test]
fn the_branch_menu_opens_on_the_newest_few_local_branches_the_base_and_remote_ones(
    cx: &mut gpui::TestAppContext,
) {
    // Two branches started in harbor's root leave the one it was on free, with five more.
    // The sample is left merging, which Git starts no branch in.
    let git = FakeGit::with_leftovers();
    git.abort_merge(Path::new(ROOT), Trust::Trusted).unwrap();
    for branch in ["spike/one", "spike/two"] {
        let new = Checkout::New(branch.into());
        git.check_out(Path::new(ROOT), Trust::Trusted, &new)
            .unwrap();
    }
    // The base is the one the changes read in the window's worktree name.
    let projects = cx.new(|_| fixtures::trusting(Arc::new(git)));
    let read = projects.update(cx, |projects, cx| projects.read_changes(ROOT.into(), cx));
    cx.run_until_parked_with_frame();
    drop(read);
    let listed = projects.read_with(cx, |projects, cx| {
        listed(projects, cx, TitleMenu::Branch, "")
    });
    let (local, remote, rule) = (&listed[0], &listed[1], &listed[2]);
    assert_eq!(local.0.as_deref(), Some("Local"));
    assert_eq!(local.1.len(), RECENT_BRANCHES + 1, "{:?}", local.1);
    assert_eq!(
        local.1.last(),
        Some(&switch("master")),
        "the base isn't last"
    );
    assert!(!local.1[..RECENT_BRANCHES].contains(&switch("master")));
    assert!(
        !local.1.contains(&switch("spike/two")),
        "listed where it is"
    );
    assert_eq!(remote.0.as_deref(), Some("Remote"));
    let newest_remote = [
        track("origin", "release/1.9"),
        track("team/mirror", "feat/offline-sync"),
    ];
    assert_eq!(remote.1, newest_remote);
    assert_eq!(*rule, (None, vec![Action::Narrow(Keyword::Branch)]));
}

#[gpui::test]
fn the_remote_branches_say_when_they_were_last_fetched_until_something_is_typed(
    cx: &mut gpui::App,
) {
    let projects = fixtures::leftover_projects(cx);
    let aside = |text| {
        let results = results(
            &query(&projects, cx, TitleMenu::Branch, text),
            TitleMenu::Branch,
        );
        let mut sections = results.sections.into_iter();
        let remote = sections.find(|it| it.label.as_deref() == Some("Remote"));
        remote.expect("a remote section").aside
    };
    assert_eq!(aside("").as_deref(), Some("Fetched 4m ago"));
    assert_eq!(aside("release"), None);
}

#[gpui::test]
fn typing_in_the_branch_menu_searches_every_branch_and_shows_a_worktrees_branch_as_it(
    cx: &mut gpui::App,
) {
    let projects = fixtures::leftover_projects(cx);
    let found = listed(&projects, cx, TitleMenu::Branch, "fix");
    let create = Action::Emit(PaletteEvent::CheckOut {
        project: HARBOR,
        checkout: Checkout::New("fix".into()),
    });
    let matches = [
        show(Some("~/code/harbor-wt/tooltip-clip")),
        switch("fix/crash-on-resize"),
        switch("morgan/fix-locale-fallback"),
        switch("hotfix/1.8.2"),
    ];
    let heading = Some("Branches and worktrees in harbor".to_owned());
    assert_eq!(found, [(heading, matches.into()), (None, vec![create])]);
    let found = listed(&projects, cx, TitleMenu::Branch, "release");
    let remote = (
        Some("Remote".to_owned()),
        vec![track("origin", "release/1.9")],
    );
    assert_eq!(found[0], remote);
}

#[gpui::test]
fn a_name_a_branch_has_offers_no_new_branch(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    for taken in ["master", "morgan/ui-scaling", "fix/tooltip-clip"] {
        let listed = listed(&projects, cx, TitleMenu::Branch, taken);
        let rules = listed.iter().filter(|(label, _)| label.is_none()).count();
        assert_eq!(rules, 0, "offered to create {taken}");
    }
}

#[gpui::test]
fn a_menu_says_when_nothing_matches_and_keeps_its_command(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let expected = [
        (
            TitleMenu::Project,
            "No project matches \"zzz\"",
            Action::Emit(PaletteEvent::OpenFolder),
        ),
        (
            TitleMenu::Worktrees,
            "No worktree matches \"zzz\"",
            Action::Narrow(Keyword::Worktree),
        ),
    ];
    for (menu, title, command) in expected {
        let results = results(&query(&projects, cx, menu, "zzz"), menu);
        let empty = results.empty.as_ref().map(|(title, _)| title.to_string());
        assert_eq!(empty.as_deref(), Some(title));
        let actions: Vec<_> = results.into_items().map(|item| item.action).collect();
        assert_eq!(actions, [command]);
    }
}

#[gpui::test]
fn the_project_menu_lists_this_windows_project_first_and_the_worktree_menu_only_worktrees(
    cx: &mut gpui::App,
) {
    let projects = fixtures::leftover_projects(cx);
    let listed_projects = listed(&projects, cx, TitleMenu::Project, "");
    assert_eq!(listed_projects[0].1[0], show(None));
    assert_eq!(
        listed_projects[1],
        (None, vec![Action::Emit(PaletteEvent::OpenFolder)])
    );
    let worktrees = listed(&projects, cx, TitleMenu::Worktrees, "");
    let names: Vec<_> = worktrees
        .iter()
        .map(|(label, _)| label.as_deref())
        .collect();
    assert_eq!(names, [Some("Worktrees in harbor"), None]);
    assert_eq!(worktrees[0].1.len(), 6);
}
