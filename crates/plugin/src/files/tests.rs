use super::*;

struct Fixture {
    folder: tempfile::TempDir,
    folders: Folders,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("workspace/src/main.rs", "fn main() {}"),
            ("workspace/src/nested/lib.rs", "pub fn lib() {}"),
            ("workspace/README.md", "# Read me"),
            ("workspace/target/debug/out.rs", "built"),
            ("workspace/.git/HEAD", "ref: refs/heads/main"),
            ("secret.txt", "token"),
            ("data/index.bin", "index"),
        ] {
            let path = folder.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let folders = Folders::new([
            ("/workspace".to_owned(), folder.path().join("workspace")),
            ("/data/".to_owned(), folder.path().join("data")),
        ]);
        Self { folder, folders }
    }

    fn read(&self, paths: &[&str]) -> Vec<Result<Vec<u8>, FileError>> {
        let paths = paths.iter().map(|path| (*path).to_owned()).collect();
        self.folders.read_files(host::ReadFiles { paths })
    }

    fn list(&self, folder: &str, skip: &[&str]) -> Result<Vec<String>, FileError> {
        self.folders.list_files(host::ListFiles {
            folder: folder.into(),
            skip: skip.iter().map(|name| (*name).to_owned()).collect(),
        })
    }
}

#[test]
fn files_are_read_in_order_from_every_lent_folder() {
    let fixture = Fixture::new();
    let read = fixture.read(&[
        "/workspace/src/main.rs",
        "/data/index.bin",
        "/workspace//src/nested/lib.rs",
        "/workspace/missing.rs",
        "/workspace/src",
    ]);
    assert_eq!(read[0], Ok(b"fn main() {}".to_vec()));
    assert_eq!(read[1], Ok(b"index".to_vec()));
    assert_eq!(read[2], Ok(b"pub fn lib() {}".to_vec()));
    assert_eq!(read[3], Err(FileError::NotFound));
    assert!(
        matches!(read[4], Err(FileError::Failed(_))),
        "{:?}",
        read[4]
    );
}

#[test]
fn a_large_batch_is_read_in_parallel_and_kept_in_order() {
    let fixture = Fixture::new();
    let folder = fixture.folder.path().join("workspace/many");
    fs::create_dir_all(&folder).unwrap();
    for index in 0..500 {
        fs::write(folder.join(format!("{index}.txt")), index.to_string()).unwrap();
    }
    let paths: Vec<_> = (0..500)
        .map(|index| format!("/workspace/many/{index}.txt"))
        .collect();
    let read = fixture.folders.read_files(host::ReadFiles { paths });
    for (index, read) in read.into_iter().enumerate() {
        assert_eq!(read, Ok(index.to_string().into_bytes()));
    }
}

#[test]
fn a_path_out_of_the_lent_folders_is_refused() {
    let fixture = Fixture::new();
    let refused = [
        "/workspace/../secret.txt",
        "/workspace/src/../../secret.txt",
        "/secret.txt",
        "/workspaces/src/main.rs",
        "workspace/src/main.rs",
        "/workspace/src\\..\\..\\secret.txt",
    ];
    for read in fixture.read(&refused) {
        assert_eq!(read, Err(FileError::Refused));
    }
    assert_eq!(fixture.list("/workspace/..", &[]), Err(FileError::Refused));
    assert_eq!(fixture.list("/elsewhere", &[]), Err(FileError::Refused));
}

#[test]
#[cfg(windows)]
fn a_name_windows_reads_as_another_is_refused() {
    let fixture = Fixture::new();
    let refused = [
        "/workspace/C:/secret.txt",
        "/workspace/src/main.rs:stream",
        "/workspace/README.md.",
        "/workspace/NUL",
        "/workspace/src/com1.txt",
    ];
    for read in fixture.read(&refused) {
        assert_eq!(read, Err(FileError::Refused));
    }
}

#[test]
fn a_link_is_followed_only_inside_its_folder() {
    let fixture = Fixture::new();
    let root = fixture.folder.path();
    let workspace = root.join("workspace");
    // A junction on Windows, which needs no privilege.
    sandbox::link_folder(&workspace.join("outside"), root).unwrap();
    sandbox::link_folder(&workspace.join("sources"), &workspace.join("src")).unwrap();
    let read = fixture.read(&[
        "/workspace/outside/secret.txt",
        "/workspace/sources/main.rs",
    ]);
    assert_eq!(read[0], Err(FileError::Refused));
    assert_eq!(read[1], Ok(b"fn main() {}".to_vec()));
    assert_eq!(
        fixture.list("/workspace/outside", &[]),
        Err(FileError::Refused)
    );
    let listed = fixture.list("/workspace", &[".git", "target"]).unwrap();
    assert!(!listed.iter().any(|path| path.starts_with("outside")));

    // Windows makes links to files only in developer mode or as an administrator.
    let linked = link_file(&root.join("secret.txt"), &workspace.join("leak.txt"))
        && link_file(&workspace.join("README.md"), &workspace.join("readme.md"));
    if !linked {
        return;
    }
    let read = fixture.read(&["/workspace/leak.txt", "/workspace/readme.md"]);
    assert_eq!(read[0], Err(FileError::Refused));
    assert_eq!(read[1], Ok(b"# Read me".to_vec()));
    let listed = fixture.list("/workspace", &[".git", "target"]).unwrap();
    assert!(listed.contains(&"readme.md".to_owned()), "{listed:?}");
    assert!(!listed.contains(&"leak.txt".to_owned()), "{listed:?}");
}

#[test]
fn a_folder_lists_its_files_leaving_out_the_skipped_ones() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.list("/workspace", &[".git", "target"]),
        Ok(vec![
            "README.md".to_owned(),
            "src/main.rs".to_owned(),
            "src/nested/lib.rs".to_owned(),
        ])
    );
    assert_eq!(
        fixture.list("/workspace/src/", &[]),
        Ok(vec!["main.rs".to_owned(), "nested/lib.rs".to_owned()])
    );
    assert_eq!(
        fixture.list("/workspace/missing", &[]),
        Err(FileError::NotFound)
    );
}

fn link_file(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link).is_ok();
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).is_ok();
}
