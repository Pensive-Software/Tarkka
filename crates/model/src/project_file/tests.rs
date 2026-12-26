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
fn writing_run_configurations_keeps_the_rest_of_the_file() {
    let text = "# Shared with the team\nbase_branch = \"dev\"\n\n[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n\n[[run]]\nname = \"mocks\"\ncommand = \"cargo mocks\"\n";
    let config = |name: &str, command: &str| RunConfig {
        name: name.into(),
        command: command.into(),
        kind: RunKind::Project,
        script: None,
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
fn a_run_table_without_a_command_is_an_error() {
    assert!(ProjectFile::parse("[[run]]\nname = \"tarkka\"\n").is_err());
}
