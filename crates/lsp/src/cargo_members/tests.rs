use super::*;

/// What `Cargo.toml` says in `folder` once its members are named, with a package in each of
/// `packages`.
fn named(folder: &str, text: &str, packages: &[&str]) -> String {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join(folder);
    for package in packages {
        fs::create_dir_all(workspace.join(package)).unwrap();
        fs::write(workspace.join(package).join(MANIFEST), "[package]\n").unwrap();
    }
    fs::create_dir_all(workspace.join("crates/no-package")).unwrap();
    let manifest = workspace.join(MANIFEST);
    fs::write(&manifest, text).unwrap();
    name_each(root.path()).unwrap();
    fs::read_to_string(manifest).unwrap()
}

#[test]
fn members_given_as_a_pattern_are_named() {
    let text = "# Ours.\n[workspace]\nmembers = [\"app\", \"crates/*\"]\nexclude = [\"crates/old\"]\n\n\
                [workspace.dependencies]\none = \"1\"\n";
    let packages = ["app", "crates/a", "crates/b", "crates/old", "other"];
    let expected = text.replace("\"crates/*\"", "\"crates/a\", \"crates/b\"");
    for folder in ["", "rust"] {
        assert_eq!(named(folder, text, &packages), expected);
    }
}

#[test]
fn a_workspace_without_patterns_is_left_as_it_is() {
    for text in [
        "[workspace]\nmembers = [ \"app\" ]\n",
        "[package]\nname = \"app\"\n",
        "not TOML",
    ] {
        assert_eq!(named("", text, &["app"]), text);
    }
}

#[test]
fn a_pattern_says_nothing_of_what_is_outside_the_files() {
    let root = tempfile::tempdir().unwrap();
    let files = root.path().join("files");
    for package in ["files/own", "private"] {
        fs::create_dir_all(root.path().join(package)).unwrap();
        fs::write(root.path().join(package).join(MANIFEST), "").unwrap();
    }
    for pattern in ["../*", "own/../../*", "/*"] {
        assert_eq!(matches(&files, pattern, &[]), Vec::<String>::new());
    }
    assert_eq!(matches(&files, "*", &[]), ["own"]);
}
