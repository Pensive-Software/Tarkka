use super::*;

#[test]
fn the_readme_is_the_one_at_the_root_in_any_case() {
    for (files, found) in [
        (&["docs/README.md", "README.txt", "main.rs"][..], None),
        (&["README.markdown", "readme.md"], Some("readme.md")),
        (
            &["ReadMe.Markdown", "docs/README.md"],
            Some("ReadMe.Markdown"),
        ),
    ] {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        assert_eq!(readme(&files), found.map(PathBuf::from), "{files:?}");
    }
}
