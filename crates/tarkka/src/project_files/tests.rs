use model::Identity;

use super::*;

fn repository(root: &str, identity: Identity) -> Repository {
    Repository {
        root: root.into(),
        worktrees: Vec::new(),
        identity,
        ..Repository::default()
    }
}

fn file(name: &str, project: &str) -> TomlFile {
    let text = format!("theme = \"tarkka-paper\"\n\n[project]\n{project}\n");
    TomlFile::new(name, text)
}

#[test]
fn the_strongest_signal_wins_and_ties_go_by_name() {
    let identity = Identity {
        id: Some("7f3a".into()),
        first_commits: vec!["826ac3b".into()],
        remotes: vec!["github.com/tarkka/tarkka".into()],
    };
    let moved = repository("/home/you/code/tarkka", identity);
    let texts = [
        file("by-path", "path = \"/home/you/code/tarkka\""),
        file("by-remote", "remote = \"github.com/tarkka/tarkka\""),
        file("by-commit-b", "first_commit = \"826ac3b\""),
        file("by-commit-a", "first_commit = \"826ac3b\""),
    ];
    let found = |files: &[TomlFile]| find(files, &moved).map(|(name, _, m)| (name, m));
    assert_eq!(
        found(&texts),
        Some(("by-commit-a".into(), Match::FirstCommit))
    );
    let with_id = [texts[0].clone(), file("by-id", "id = \"7f3a\"")];
    assert_eq!(found(&with_id), Some(("by-id".into(), Match::Id)));
    assert_eq!(found(&texts[..1]), Some(("by-path".into(), Match::Path)));
}

#[test]
fn a_repository_with_no_commits_is_found_by_its_path() {
    let fresh = repository("/home/you/code/new", Identity::default());
    let texts = [file("new", "path = \"/home/you/code/new\"")];
    assert_eq!(find(&texts, &fresh).map(|(_, _, m)| m), Some(Match::Path));
    let elsewhere = repository("/home/you/code/moved", Identity::default());
    assert!(find(&texts, &elsewhere).is_none());
}

#[test]
fn recording_keeps_the_settings_and_the_files_id() {
    let identity = Identity {
        id: None,
        first_commits: vec!["826ac3b".into()],
        remotes: Vec::new(),
    };
    let clone = repository("/home/you/clone", identity);
    let (id, text) = recorded(
        "# Mine\ntheme = \"tarkka-paper\"\n\n[project]\nid = \"7f3a\"\nremote = \"github.com/tarkka/tarkka\"\n",
        &clone,
    );
    assert_eq!(id, "7f3a");
    let table: toml::Table = text.parse().unwrap();
    let project = table["project"].as_table().unwrap();
    assert_eq!(project["first_commit"].as_str(), Some("826ac3b"));
    assert_eq!(project["remote"].as_str(), Some("github.com/tarkka/tarkka"));
    assert_eq!(project["path"].as_str(), Some("/home/you/clone"));
    assert!(text.contains("# Mine\ntheme = \"tarkka-paper\""), "{text}");
}

#[test]
fn a_new_file_takes_the_folders_name_unless_its_taken() {
    let repository = repository("/home/you/code/tarkka", Identity::default());
    assert_eq!(free_name(&repository, &[]), "tarkka");
    let taken = [file("tarkka", ""), file("tarkka-2", "")];
    assert_eq!(free_name(&repository, &taken), "tarkka-3");
}
