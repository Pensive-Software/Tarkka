use super::*;

#[test]
fn folders_and_files_encode_once_and_match_however_a_server_spells_them() {
    let root = if cfg!(windows) {
        folder_uri(Path::new("C:\\Projects\\my app")).unwrap()
    } else {
        folder_uri(Path::new("/Projects/my app/")).unwrap()
    };
    let expected = if cfg!(windows) {
        "file:///C:/Projects/my%20app"
    } else {
        "file:///Projects/my%20app"
    };
    assert_eq!(root, expected);
    let file = file_uri(&root, Path::new("src/naïve #1.rs")).unwrap();
    assert_eq!(file, format!("{expected}/src/na%C3%AFve%20%231.rs"));
    assert!(folder_uri(Path::new("relative")).is_err());
    if cfg!(windows) {
        for (path, uri) in [
            (r"\\?\C:\Projects\app", "file:///C:/Projects/app"),
            (
                r"\\wsl.localhost\Ubuntu\home\sam\app",
                "file://wsl.localhost/Ubuntu/home/sam/app",
            ),
            (r"\\?\UNC\server\share\app\", "file://server/share/app"),
        ] {
            assert_eq!(folder_uri(Path::new(path)).unwrap(), uri, "{path}");
        }
    }

    let inside = relative(&root, &format!("{expected}/src/na%C3%AFve.rs"));
    assert_eq!(inside, Some(PathBuf::from("src/naïve.rs")));
    assert_eq!(relative(&root, &format!("{expected}x/main.rs")), None);
    assert_eq!(relative(&root, "file:///elsewhere/main.rs"), None);
    let local = if cfg!(windows) {
        "C:/Projects/my app/src/a.rs"
    } else {
        "/Projects/my app/src/a.rs"
    };
    assert_eq!(path(&format!("{expected}/src/a.rs")), Some(local.into()));
    assert_eq!(path("https://example.com/a.rs"), None);

    let sent = key("file:///C:/Projects/my%20app/src/main.rs");
    for spelling in [
        "file:///c:/Projects/my%20app/src/main.rs",
        "file:///c%3A/Projects/my%20app/src/main.rs",
        "file:///C%3a/Projects/my app/src/main.rs",
    ] {
        assert_eq!(key(spelling), sent, "{spelling}");
    }
    // Only the drive letter's case is loose.
    assert_ne!(key("file:///C:/projects/my%20app/src/main.rs"), sent);
    assert_ne!(
        key("file:///Workspace/main.rs"),
        key("file:///workspace/main.rs")
    );
}
