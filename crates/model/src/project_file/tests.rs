use super::*;

#[test]
fn reads_each_run_table_in_order_and_ignores_other_tables() {
    let text = r#"
            icon = "logo.svg"

            [[run]]
            name = "tarkka"
            command = "cargo run"

            [[run]]
            name = "mocks"
            command = "cargo mocks"
        "#;
    let names: Vec<String> = ProjectFile::parse(text)
        .unwrap()
        .run
        .into_iter()
        .map(|config| config.name)
        .collect();
    assert_eq!(names, ["tarkka", "mocks"]);
}

#[test]
fn a_file_without_run_tables_has_none() {
    let file = ProjectFile::parse("icon = \"logo.svg\"\n").unwrap();
    assert!(file.run.is_empty());
}

#[test]
fn writing_run_configurations_keeps_the_rest_of_the_file() {
    let text = "# Shared with the team\nbase_branch = \"dev\"\n\n[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n\n[[run]]\nname = \"mocks\"\ncommand = \"cargo mocks\"\n";
    let config = |name: &str, command: &str| RunConfig {
        name: name.into(),
        command: command.into(),
        kind: RunKind::Project,
    };
    let run = [
        config("tarkka", "cargo run --release"),
        config("docs", "mdbook serve"),
    ];
    let written = ProjectFile::with_run(text, &run, None).unwrap();
    let file = ProjectFile::parse(&written).unwrap();
    assert_eq!(file.run, run);
    assert_eq!(file.base_branch.as_deref(), Some("dev"));
    for kept in ["# Shared with the team", "# The app", "folder = \"app\""] {
        assert!(written.contains(kept), "{kept} is gone from:\n{written}");
    }

    let none = ProjectFile::with_run(&written, &[], None).unwrap();
    assert!(!none.contains("[[run]]"), "{none}");
    assert!(none.contains("base_branch"));
}

#[test]
fn a_renamed_run_configuration_keeps_its_table() {
    let text = "[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n";
    let run = [RunConfig {
        name: "app".into(),
        command: "cargo run".into(),
        kind: RunKind::Project,
    }];
    let renamed = Rename {
        from: "tarkka".into(),
        to: "app".into(),
    };
    let written = ProjectFile::with_run(text, &run, Some(&renamed)).unwrap();
    assert_eq!(ProjectFile::parse(&written).unwrap().run, run);
    for kept in ["# The app", "folder = \"app\""] {
        assert!(written.contains(kept), "{kept} is gone from:\n{written}");
    }
}

#[test]
fn a_run_table_without_a_command_is_an_error() {
    assert!(ProjectFile::parse("[[run]]\nname = \"tarkka\"\n").is_err());
}
