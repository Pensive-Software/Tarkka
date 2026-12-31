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
