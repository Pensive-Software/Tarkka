use super::*;

const JAVA: &str = r#"
id = "soopy-java"
name = "Soopy Java"
version = "0.1.0"

[[language_server]]
id = "soopy-java"
name = "Soopy Java"
module = "soopy-java.wasm"
languages = ["java"]
group = { id = "java", name = "Java" }

[[language_server.option]]
key = "inspections"
name = "Inspections"
choices = [{ value = "all", label = "All" }, { value = "errors", label = "Errors only" }]
"#;

#[test]
fn a_manifest_lists_its_servers_and_their_options() {
    let manifest = Manifest::parse(JAVA).unwrap();
    let [server] = manifest.language_servers.as_slice() else {
        panic!("{manifest:?}");
    };
    assert_eq!(server.languages, ["java"]);
    assert_eq!(server.group.name, "Java");
    assert_eq!(server.options[0].choices[0].value, "all");
}

#[test]
fn a_module_outside_the_plugin_is_refused() {
    for module in ["../other/server.wasm", "/usr/lib/server.wasm", ""] {
        let text = JAVA.replace("soopy-java.wasm", module);
        assert!(Manifest::parse(&text).is_err(), "{module}");
    }
}

#[test]
fn ids_are_plain() {
    let text = JAVA.replace("id = \"soopy-java\"\nname", "id = \"Soopy Java\"\nname");
    assert!(Manifest::parse(&text).is_err());
}

#[test]
fn unknown_keys_are_refused() {
    assert!(Manifest::parse(&format!("{JAVA}\nnetwork = true\n")).is_err());
}

/// `JAVA` asking for a folder of `kind`, seen at `guest`.
fn with_folder(kind: &str, guest: &str) -> String {
    format!("{JAVA}\n[[folder]]\nkind = \"{kind}\"\nguest = \"{guest}\"\nwhy = \"To read\"\n")
}

#[test]
fn a_manifest_asks_for_folders_by_kind() {
    let text = format!(
        "{}\n[[folder]]\nkind = \"maven-repository\"\nguest = \"/m2\"\nwhy = \"Libraries\"\n",
        with_folder("jdks", "/deps/jdks")
    );
    let manifest = Manifest::parse(&text).unwrap();
    let kinds: Vec<_> = (manifest.folders.iter())
        .map(|folder| (folder.kind, folder.guest.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (FolderKind::Jdks, "/deps/jdks"),
            (FolderKind::MavenRepository, "/m2")
        ]
    );
}

#[test]
fn a_folder_of_a_kind_tarkka_does_not_know_is_refused() {
    assert!(Manifest::parse(&with_folder("home", "/home")).is_err());
}

#[test]
fn a_folder_is_seen_at_a_plain_path_of_its_own() {
    for guest in [
        "jdks",
        "/",
        "/jdks/",
        "/a//b",
        "/a/../b",
        "/workspace",
        "/workspace/jdks",
        "/data",
        "/worktree-data",
        "/lent",
        "/plugin/x",
    ] {
        assert!(
            Manifest::parse(&with_folder("jdks", guest)).is_err(),
            "{guest}"
        );
    }
    let both = format!(
        "{}\n[[folder]]\nkind = \"maven-repository\"\nguest = \"/jdks/m2\"\nwhy = \"x\"\n",
        with_folder("jdks", "/jdks")
    );
    assert!(Manifest::parse(&both).is_err());
}

#[test]
fn every_kind_is_read_by_the_name_the_protocol_gives_it() {
    for kind in FolderKind::ALL {
        let manifest = Manifest::parse(&with_folder(kind.key(), "/x")).unwrap();
        assert_eq!(manifest.folders[0].kind, kind);
    }
}

/// `JAVA` with an option of `kind`, and `more` in its table.
fn with_option(kind: &str, more: &str) -> String {
    format!(
        "{JAVA}\n[[language_server.option]]\nkey = \"own\"\nname = \"Own\"\nkind = \"{kind}\"\n{more}\n"
    )
}

#[test]
fn an_option_has_choices_only_when_it_is_a_choice() {
    let choices = "choices = [{ value = \"a\", label = \"A\" }]";
    let kind = |text: &str| {
        Manifest::parse(text)
            .map(|manifest| manifest.language_servers[0].options.last().unwrap().kind)
    };
    assert_eq!(
        kind(&with_option("choice", choices)).unwrap(),
        OptionKind::Choice
    );
    assert!(kind(&with_option("choice", "")).is_err());
    for (name, expected) in [
        ("strings", OptionKind::Strings),
        ("paths", OptionKind::Paths),
    ] {
        assert_eq!(kind(&with_option(name, "")).unwrap(), expected);
        assert!(kind(&with_option(name, choices)).is_err());
    }
}

#[test]
fn a_jdk_option_needs_the_jdks() {
    let option = with_option("jdk", "");
    assert!(Manifest::parse(&option).is_err());
    let folder = "[[folder]]\nkind = \"jdks\"\nguest = \"/jdks\"\nwhy = \"To read\"\n";
    assert!(Manifest::parse(&format!("{option}\n{folder}")).is_ok());
}
