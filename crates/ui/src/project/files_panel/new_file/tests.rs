use super::*;

#[test]
fn a_name_is_a_path_inside_the_folder() {
    let folder = Path::new("crates/ui/src");
    assert_eq!(
        new_path(folder, " rows/mod.rs "),
        Ok(PathBuf::from("crates/ui/src/rows/mod.rs"))
    );
    assert_eq!(new_path(Path::new(""), "a.rs"), Ok(PathBuf::from("a.rs")));
    for refused in [
        "",
        "  ",
        "rows/",
        "../outside.rs",
        "a/../b.rs",
        "/etc/passwd",
        "./a.rs",
    ] {
        assert!(new_path(folder, refused).is_err(), "{refused:?} was taken");
    }
}

#[test]
fn a_listed_file_or_folder_is_taken() {
    let files = WorktreeFiles {
        files: vec!["src/lib.rs".into()],
        ignored_files: vec![".env".into()],
        ignored_folders: vec!["target".into()],
    };
    for path in ["src/lib.rs", "src", ".env", "target"] {
        assert!(taken(&files, Path::new(path)), "{path} is free");
    }
    assert!(!taken(&files, Path::new("src/lib")));
    assert!(
        !taken(&files, Path::new("target/debug/new.rs")),
        "an ignored folder's contents aren't listed"
    );
}
