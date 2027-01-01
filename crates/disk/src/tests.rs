use std::os::unix::fs::{PermissionsExt as _, symlink};

use super::*;

#[test]
fn toml_files_follow_links_and_leave_out_what_cant_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shared");
    fs::create_dir_all(folder.join("folder.toml")).unwrap();
    fs::write(folder.join("folder.toml/inside.toml"), "no\n").unwrap();
    fs::write(folder.join("b.toml"), "b\n").unwrap();
    fs::write(folder.join("notes.md"), "no\n").unwrap();
    fs::write(folder.join(".toml"), "no\n").unwrap();
    fs::write(folder.join("bad.toml"), [0xff]).unwrap();
    fs::write(dir.path().join("elsewhere"), "a\n").unwrap();
    symlink("../elsewhere", folder.join("a.toml")).unwrap();

    assert_eq!(
        toml_files(&folder).unwrap(),
        [TomlFile::new("a", "a\n"), TomlFile::new("b", "b\n")]
    );
}

#[test]
fn a_linked_folder_is_a_file_and_a_socket_isnt_listed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("target");
    fs::create_dir_all(folder.join("debug")).unwrap();
    symlink("..", folder.join("around")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(folder.join("socket")).unwrap();

    let listed = read_folder(dir.path(), Path::new("target")).unwrap();
    assert_eq!(listed.files, [Path::new("target/around")]);
    assert_eq!(listed.folders, [Path::new("target/debug")]);
}

#[test]
fn replacing_keeps_permissions_and_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.sh");
    let link = dir.path().join("link.sh");
    fs::write(&script, "echo old\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    symlink("run.sh", &link).unwrap();

    replace_file(&link, "echo new\n").unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo new\n");
    let mode = fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn creating_makes_folders_and_never_replaces_what_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = Path::new("new/file.rs");

    create_file(root, file).unwrap();
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), "");

    fs::write(root.join(file), "kept\n").unwrap();
    let error = create_file(root, file).unwrap_err();
    assert_eq!(error.to_string(), "new/file.rs already exists");
    assert_eq!(fs::read_to_string(root.join(file)).unwrap(), "kept\n");
    assert!(create_file(root, Path::new("new")).is_err());
    let inside_a_file = create_file(root, Path::new("new/file.rs/inside.rs")).unwrap_err();
    assert!(format!("{inside_a_file:#}").contains("new/file.rs/inside.rs"));
    symlink("missing", root.join("dangling")).unwrap();
    assert!(create_file(root, Path::new("dangling")).is_err());
}

#[test]
fn creating_never_follows_a_folder_thats_a_link() {
    let (outside, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    symlink(outside.path(), dir.path().join("link")).unwrap();

    assert!(create_file(dir.path(), Path::new("link/escaped.rs")).is_err());
    assert!(!outside.path().join("escaped.rs").exists());
}

#[test]
fn replacing_through_a_dangling_symlink_creates_its_target_and_folder() {
    let dir = tempfile::tempdir().unwrap();
    let dotfiles = dir.path().join("dotfiles").join("tarkka.toml");
    let link = dir.path().join("settings.toml");
    symlink(&dotfiles, &link).unwrap();

    replace_file(&link, "density = \"dense\"\n").unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(&dotfiles).unwrap(),
        "density = \"dense\"\n"
    );
}

#[test]
fn a_linked_file_is_found_only_inside_the_folder() {
    let (outside, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let root = dir.path();
    let secret = outside.path().join("secret");
    fs::write(&secret, "no\n").unwrap();
    for folder in ["docs", ".git", "docs/.Git"] {
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("config"), "text\n").unwrap();
    }
    let climbed = Path::new("..").join(
        secret
            .strip_prefix(outside.path().parent().unwrap())
            .unwrap(),
    );
    for (target, link) in [
        (Path::new("docs/config"), "link"),
        (Path::new("../link"), "docs/to_link"),
        (Path::new(".git"), "git"),
        (Path::new("loop"), "loop"),
        (outside.path(), "out"),
        (&climbed, "climbs"),
        // It's refused without a look at where it leads.
        (&root.join("docs/config"), "absolute"),
    ] {
        symlink(target, root.join(link)).unwrap();
    }

    let found = |path: &Path| linked_file(root, path).ok();
    for inside in ["docs/config", "link", "docs/to_link", "docs/../docs/config"] {
        let config = Some("docs/config".into());
        assert_eq!(found(Path::new(inside)), config, "{inside}");
    }
    assert!(root.join(&climbed).exists());
    for refused in [&climbed, &secret] {
        assert_eq!(found(refused), None, "{}", refused.display());
    }
    for refused in [
        "out/secret",
        "climbs",
        "absolute",
        "loop",
        ".git/config",
        "git/config",
        "docs/.Git/config",
        "docs",
        "missing",
    ] {
        assert_eq!(found(Path::new(refused)), None, "{refused}");
    }
}
