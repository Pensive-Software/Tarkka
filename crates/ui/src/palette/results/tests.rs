use gpui::App;
use model::fixtures::{self, HARBOR, TARKKA};

use super::*;
use crate::{
    palette::options::{ACTIVE_DAYS, SCRIM, SHOW_TABS},
    project::StashVerb,
};

fn labels(results: Results) -> Vec<String> {
    results
        .sections
        .into_iter()
        .map(|section| {
            let label = section.label.unwrap_or_default();
            format!("{label} ({})", section.items.len())
        })
        .collect()
}

fn query<'a>(
    projects: &'a Projects,
    cx: &'a App,
    tab: Tab,
    keyword: Option<&'a Keyword>,
    text: &'a str,
) -> Query<'a> {
    let root = Path::new(fixtures::TARKKA_ROOT);
    Query {
        open_file: None,
        projects,
        cx,
        shown: Some((TARKKA, root)),
        changes: projects.changes(root, cx),
        file: None,
        worktree_parent: None,
        desktop: Box::leak(Box::default()),
        tab,
        keyword,
        leaving: &[],
        menu: None,
        text,
        settings: &[],
        active_days: 7,
        // Nothing bound, so rows name no keys.
        keymap: Box::leak(Box::default()),
        projects_folder: None,
    }
}

#[gpui::test]
fn a_clone_goes_in_the_projects_folder_or_one_picked(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let folder = ProjectsFolder {
        path: "/home/you/Projects".into(),
        shown: "~/Projects".into(),
    };
    let url = "git@github.com:zed-industries/zed.git";
    let query = Query {
        open_file: None,
        projects_folder: Some(&folder),
        ..query(&projects, cx, Tab::All, None, url)
    };
    let clone = results(&query).into_items().next().unwrap();
    let request = |into: Option<&str>| {
        Action::Emit(PaletteEvent::MakeRepository(NewRepository {
            url: Some(url.into()),
            name: "zed".into(),
            into: into.map(PathBuf::from),
        }))
    };
    assert_eq!(clone.action, request(Some("/home/you/Projects")));
    assert_eq!(clone.secondary, request(None));
}

#[gpui::test]
fn the_new_keyword_makes_a_repository_named_for_the_query(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::New;
    let folder = ProjectsFolder {
        path: "/home/you/Projects".into(),
        shown: "~/Projects".into(),
    };
    let typed = |text| {
        let query = Query {
            open_file: None,
            projects_folder: Some(&folder),
            ..query(&projects, cx, Tab::All, Some(&keyword), text)
        };
        results(&query)
    };
    assert!(typed("").empty.is_some());
    assert!(typed("docs/site").empty.is_some());
    assert!(typed("..").empty.is_some());
    assert!(typed("C:docs").empty.is_some());
    let create = typed(" lantern-docs ").into_items().next().unwrap();
    let request = |into: Option<&str>| {
        Action::Emit(PaletteEvent::MakeRepository(NewRepository {
            url: None,
            name: "lantern-docs".into(),
            into: into.map(PathBuf::from),
        }))
    };
    assert_eq!(create.action, request(Some("/home/you/Projects")));
    assert_eq!(create.secondary, request(None));
}

#[gpui::test]
fn the_clone_keyword_asks_for_a_url_until_one_is_typed(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Clone;
    let typing = results(&query(&projects, cx, Tab::All, Some(&keyword), "zed"));
    assert!(typing.sections.is_empty());
    assert!(typing.empty.is_some());
    let url = "https://github.com/zed-industries/zed";
    let pasted = results(&query(&projects, cx, Tab::All, Some(&keyword), url));
    assert_eq!(labels(pasted)[0], "Clone (1)");
}

#[gpui::test]
fn active_groups_recent_work_by_age(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let results = results(&query(&projects, cx, Tab::Active, None, ""));
    assert_eq!(
        results.sections[0].aside.as_deref(),
        Some("14 across 4 projects")
    );
    assert_eq!(
        labels(results),
        ["Last hour (5)", "Today (4)", "This week (5)"]
    );
}

#[gpui::test]
fn the_setting_keyword_lists_settings_under_their_sections(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let rows: Vec<SettingRow> = [&SHOW_TABS as &dyn AnySetting, &SCRIM, &ACTIVE_DAYS]
        .into_iter()
        .map(|setting| SettingRow {
            section: "Command palette",
            setting,
            state: ControlState::Toggle(true),
        })
        .collect();
    let keyword = Keyword::Setting;
    let search = |text| Query {
        open_file: None,
        settings: &rows,
        ..query(&projects, cx, Tab::All, Some(&keyword), text)
    };
    assert_eq!(labels(results(&search(""))), ["Command palette (3)"]);
    assert_eq!(labels(results(&search("scrim"))), ["Command palette (1)"]);
    let first = results(&search("scrim")).into_items().next().unwrap();
    assert_eq!(first.action, Action::Step("palette.scrim"));
}

#[gpui::test]
fn a_stash_is_found_by_the_branch_it_shows(cx: &mut App) {
    let projects = fixtures::stashed_projects(|_| {}, cx);
    let keyword = Keyword::Stash;
    let found = results(&query(
        &projects,
        cx,
        Tab::All,
        Some(&keyword),
        "gutter-icons",
    ));
    let actions: Vec<_> = found.into_items().map(|item| item.action).collect();
    let stash = &fixtures::stashes()[2];
    assert_eq!(
        actions,
        [Action::Emit(PaletteEvent::Stashed(
            StashVerb::Pop,
            stash.sha.clone()
        ))]
    );
}

#[gpui::test]
fn active_only_looks_back_as_far_as_the_setting_says(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let three_days = Query {
        open_file: None,
        active_days: 3,
        ..query(&projects, cx, Tab::Active, None, "")
    };
    assert_eq!(
        labels(results(&three_days)),
        ["Last hour (5)", "Today (4)", "This week (4)"]
    );
}

#[gpui::test]
fn settings_only_shows_when_searched_for(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let commands = |text| labels(results(&query(&projects, cx, Tab::Commands, None, text)));
    assert!(!commands("").contains(&"Tarkka (1)".to_string()));
    assert_eq!(commands("sett"), ["Tarkka (1)"]);
}

#[gpui::test]
fn a_project_keyword_lists_only_that_projects_work(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Project(Some(HARBOR));
    let results = results(&query(&projects, cx, Tab::All, Some(&keyword), "fix"));
    assert_eq!(
        labels(results),
        ["Branches and worktrees in harbor (4)", "Commands (1)"]
    );
}

#[gpui::test]
fn the_branch_keyword_offers_to_create_the_query_in_this_project(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let results = results(&query(
        &projects,
        cx,
        Tab::All,
        Some(&Keyword::Branch),
        "fix",
    ));
    let create = results.into_items().find_map(|item| match item.action {
        Action::Emit(PaletteEvent::CheckOut {
            project,
            checkout: Checkout::New(name),
        }) => Some((project, name)),
        _ => None,
    });
    assert_eq!(create, Some((TARKKA, "fix".into())));
}

fn worktree_actions(text: &str, cx: &mut App) -> Vec<Action> {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Worktree;
    let results = results(&query(&projects, cx, Tab::All, Some(&keyword), text));
    let actions = results.into_items().map(|item| item.action);
    actions
        .filter(|action| matches!(action, Action::Emit(PaletteEvent::AddWorktree { .. })))
        .collect()
}

fn add_worktree(folder: &str, checkout: Checkout) -> Action {
    Action::Emit(PaletteEvent::AddWorktree {
        project: TARKKA,
        folder: folder.into(),
        checkout,
        new_window: false,
    })
}

#[gpui::test]
fn the_worktree_keyword_lists_branches_no_worktree_has_beside_the_project(cx: &mut App) {
    // feat/command-palette is checked out, and origin's master has a local branch.
    assert_eq!(
        worktree_actions("", cx),
        [
            add_worktree(
                "~/Projects/tarkka-worktrees/master",
                Checkout::Existing("master".into())
            ),
            add_worktree(
                "~/Projects/tarkka-worktrees/morgan-devtools-panel",
                Checkout::Track {
                    branch: "morgan/devtools-panel".into(),
                    upstream: "origin/morgan/devtools-panel".into(),
                }
            ),
        ]
    );
}

#[gpui::test]
fn a_new_worktree_branch_starts_here_or_from_the_newest_base(cx: &mut App) {
    let folder = "~/Projects/tarkka-worktrees/fix-tooltip";
    assert_eq!(
        worktree_actions("fix/tooltip", cx),
        [
            add_worktree(folder, Checkout::New("fix/tooltip".into())),
            add_worktree(
                folder,
                Checkout::NewFrom {
                    branch: "fix/tooltip".into(),
                    start: "origin/master".into(),
                }
            ),
        ]
    );
    assert!(
        !worktree_actions("master", cx).iter().any(|action| matches!(
            action,
            Action::Emit(PaletteEvent::AddWorktree {
                checkout: Checkout::New(_),
                ..
            })
        )),
        "offered to create a branch that exists"
    );
}

fn on_detached_head<'a>(query: Query<'a>, cx: &'a App) -> Query<'a> {
    let detached = Path::new(fixtures::TARKKA_DETACHED);
    Query {
        open_file: None,
        shown: Some((TARKKA, detached)),
        changes: query.projects.changes(detached, cx),
        ..query
    }
}

#[gpui::test]
fn a_detached_head_starts_a_new_worktree_branch_only_from_the_base(cx: &mut App) {
    let projects = fixtures::detached_projects(false, cx);
    let keyword = Keyword::Worktree;
    let typed = query(&projects, cx, Tab::All, Some(&keyword), "fix/tooltip");
    let actions: Vec<_> = results(&on_detached_head(typed, cx))
        .into_items()
        .map(|item| item.action)
        .collect();
    assert_eq!(
        actions,
        [add_worktree(
            "~/Projects/tarkka-worktrees/fix-tooltip",
            Checkout::NewFrom {
                branch: "fix/tooltip".into(),
                start: "origin/master".into(),
            }
        )]
    );
}

#[gpui::test]
fn the_merge_keyword_lists_every_other_local_branch_then_the_remote_ones(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Merge;
    let results = results(&query(&projects, cx, Tab::All, Some(&keyword), ""));
    assert_eq!(
        results.sections[0].aside.as_deref(),
        Some("Into feat/command-palette")
    );
    let merged: Vec<_> = results
        .into_items()
        .map(|item| match item.action {
            Action::Emit(PaletteEvent::Merge { project, branch }) => (project, branch.to_string()),
            action => panic!("{action:?} isn't a merge"),
        })
        .collect();
    let from = |branch: &str| (TARKKA, branch.to_string());
    assert_eq!(
        merged,
        [
            from("master"),
            from("origin/master"),
            from("origin/feat/command-palette"),
            from("origin/morgan/devtools-panel"),
        ]
    );
}

#[gpui::test]
fn abort_merge_shows_on_a_detached_head(cx: &mut App) {
    let projects = fixtures::detached_projects(true, cx);
    let typed = query(&projects, cx, Tab::Commands, None, "");
    let mut items = results(&on_detached_head(typed, cx)).into_items();
    assert!(items.any(|item| item.action == Action::Emit(PaletteEvent::AbortMerge)));
}

#[gpui::test]
fn a_remote_with_a_slash_in_its_name_is_split_off_whole(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Worktree;
    let harbor = Query {
        open_file: None,
        shown: Some((HARBOR, Path::new("~/code/harbor"))),
        ..query(&projects, cx, Tab::All, Some(&keyword), "")
    };
    let started: Vec<_> = results(&harbor)
        .into_items()
        .filter_map(|item| match item.action {
            Action::Emit(PaletteEvent::AddWorktree {
                folder,
                checkout: Checkout::Track { branch, upstream },
                ..
            }) => Some((folder, branch, upstream)),
            _ => None,
        })
        .collect();
    let from = |folder: &str, branch: &str, upstream: &str| {
        (PathBuf::from(folder), branch.into(), upstream.into())
    };
    assert_eq!(
        started,
        [
            from(
                "~/code/harbor-worktrees/release-1.9",
                "release/1.9",
                "origin/release/1.9"
            ),
            from(
                "~/code/harbor-worktrees/feat-offline-sync",
                "feat/offline-sync",
                "team/mirror/feat/offline-sync"
            ),
        ]
    );
}

#[gpui::test]
fn a_remote_with_a_slash_in_its_name_is_matched_and_merged_by_its_full_name(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Merge;
    let harbor = Query {
        open_file: None,
        shown: Some((HARBOR, Path::new("~/code/harbor"))),
        ..query(&projects, cx, Tab::All, Some(&keyword), "mirror")
    };
    let mut merged: Vec<_> = results(&harbor)
        .into_items()
        .map(|item| match item.action {
            Action::Emit(PaletteEvent::Merge { branch, .. }) => branch.to_string(),
            action => panic!("{action:?} isn't a merge"),
        })
        .collect();
    merged.sort();
    assert_eq!(
        merged,
        ["team/mirror/feat/offline-sync", "team/mirror/release/1.9"]
    );
}

#[gpui::test]
fn a_branch_checked_out_elsewhere_lists_its_worktree(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Worktree;
    let typed = query(
        &projects,
        cx,
        Tab::All,
        Some(&keyword),
        "feat/palette-scopes",
    );
    let actions: Vec<_> = results(&typed)
        .into_items()
        .map(|item| item.action)
        .collect();
    let worktree = Action::Emit(PaletteEvent::Open {
        project: TARKKA,
        worktree: Some("~/Projects/tarkka-wt/palette-scopes".into()),
        new_window: false,
    });
    assert_eq!(actions, [worktree]);
}

#[gpui::test]
fn the_worktree_list_starts_with_the_one_shown_then_the_newest_change(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let keyword = Keyword::Worktree;
    let harbor = Query {
        shown: Some((HARBOR, Path::new("~/code/harbor-wt/retry-backoff"))),
        ..query(&projects, cx, Tab::All, Some(&keyword), "")
    };
    let results = results(&harbor);
    assert_eq!(
        results.sections[0].aside.as_deref(),
        Some("Compared with master")
    );
    let folders: Vec<_> = results
        .into_items()
        .filter_map(|item| match item.action {
            Action::Emit(PaletteEvent::Open { worktree, .. }) => Some(worktree),
            _ => None,
        })
        .collect();
    let linked = |folder: &str| Some(PathBuf::from("~/code/harbor-wt").join(folder));
    assert_eq!(
        folders,
        [
            linked("retry-backoff"),
            // The main worktree, changed 26 minutes ago.
            Some("~/code/harbor".into()),
            linked("settings-search"),
            linked("tooltip-clip"),
            linked("keymap-export"),
            linked("bisect-1.8"),
        ]
    );
}

#[gpui::test]
fn only_worktrees_open_in_a_new_window(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let items: Vec<Item> = results(&query(&projects, cx, Tab::Active, None, ""))
        .into_items()
        .collect();
    let branch = items
        .iter()
        .find(|item| matches!(item.action, Action::Emit(PaletteEvent::CheckOut { .. })))
        .expect("a branch that isn't checked out anywhere");
    assert_eq!(branch.secondary, Action::None);
    let worktree = items
        .iter()
        .find(|item| matches!(item.action, Action::Emit(PaletteEvent::Open { .. })))
        .expect("a worktree");
    assert!(matches!(
        worktree.secondary,
        Action::Emit(PaletteEvent::Open {
            new_window: true,
            ..
        })
    ));
}

#[gpui::test]
fn nothing_matching_in_a_project_offers_to_search_everywhere(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let keyword = Keyword::Project(Some(HARBOR));
    let results = results(&query(&projects, cx, Tab::All, Some(&keyword), "qwerty"));
    assert!(results.empty.is_some());
    let first = results.into_items().next().unwrap();
    assert_eq!(first.action, Action::ClearKeyword);
}

#[test]
fn clone_urls_name_their_repository() {
    for url in [
        "https://github.com/zed-industries/zed.git",
        "https://github.com/zed-industries/zed",
        "git@github.com:zed-industries/zed.git",
        "https://github.com/zed-industries/zed?tab=readme-ov-file#zed",
    ] {
        let repo = clone_url(url).unwrap();
        assert_eq!(repo.path, "zed-industries/zed");
        assert_eq!(repo.name, "zed");
    }
    assert!(clone_url("zed").is_none());
    assert_eq!(
        clone_url("https://github.com/zed-industries/zed?tab=readme")
            .unwrap()
            .url,
        "https://github.com/zed-industries/zed"
    );
    for page in [
        "https://github.com/zed-industries/zed/tree/main",
        "https://github.com/zed-industries/zed/blob/main/README.md",
        "https://github.com/zed-industries/zed/pull/42",
        "https://gitlab.com/group/project/-/tree/main",
    ] {
        assert!(clone_url(page).is_none(), "{page}");
    }
}
