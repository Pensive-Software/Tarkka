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
