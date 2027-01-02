use super::*;

#[test]
fn a_file_is_from_the_package_its_path_says_or_its_folder() {
    let root = Path::new(if cfg!(windows) { "C:/" } else { "/" });
    let from = |path: &str| from(&root.join(path));
    assert_eq!(
        from("rustup/toolchains/stable/lib/rustlib/src/rust/library/core/src/option.rs"),
        "core, Rust's standard library"
    );
    let registry = "cargo/registry/src/index.crates.io-1949";
    for (folder, named) in [
        ("serde-1.0.228", "serde 1.0.228"),
        ("aho-corasick-1.0.0-rc.1", "aho-corasick 1.0.0-rc.1"),
        ("unversioned", "unversioned"),
    ] {
        assert_eq!(from(&format!("{registry}/{folder}/src/lib.rs")), named);
    }
    assert_eq!(from("app/node_modules/zod/index.d.ts"), "zod");
    assert_eq!(
        from("app/node_modules/a/node_modules/@types/node/fs.d.ts"),
        "@types/node"
    );
    let elsewhere = root.join("other/src");
    assert_eq!(from("other/src/lib.rs"), elsewhere.display().to_string());
    // A file where a package's folder would be.
    let beside = root.join("app/node_modules");
    assert_eq!(
        from("app/node_modules/x.d.ts"),
        beside.display().to_string()
    );
}

#[test]
fn only_a_file_on_this_computer_is_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("lib.rs");
    fs::write(&path, "pub fn answer() {}").unwrap();
    let root = uri::folder_uri(folder.path()).unwrap();
    let (found, text) = file(&format!("{root}/lib.rs")).unwrap();
    assert_eq!(text, "pub fn answer() {}");
    assert_eq!(&*found.name, "lib.rs");
    assert_eq!(file(&found.id).unwrap().0, found);

    for other in ["", "/missing.rs"] {
        assert!(file(&format!("{root}{other}")).is_err(), "{other}");
    }
    // A share, and nothing that's a file's.
    for uri in [
        "file://localhost/c$/lib.rs",
        "bundled:///lib.d.ts",
        "file:///",
    ] {
        assert!(file(uri).is_err(), "{uri}");
    }
}
