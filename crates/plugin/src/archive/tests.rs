use std::io::Write as _;

use zip::write::SimpleFileOptions;

use super::*;

/// A zip of `files`, each a name and its text, or a folder when the name ends with `/`.
fn zip(files: &[(&str, &str)]) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
    for (name, text) in files {
        if name.ends_with('/') {
            zip.add_directory(*name, SimpleFileOptions::default())
                .unwrap();
        } else {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
    }
    zip.finish().unwrap();
    file
}

#[test]
fn every_file_is_unpacked_where_the_zip_has_it() {
    let folder = tempfile::tempdir().unwrap();
    let archive = zip(&[
        ("plugin.toml", "manifest"),
        ("data/", ""),
        ("data/deep/a.txt", "a"),
    ]);
    unpack(archive.path(), folder.path()).unwrap();
    let read = |path: &str| fs::read_to_string(folder.path().join(path)).unwrap();
    assert_eq!(read("plugin.toml"), "manifest");
    assert_eq!(read("data/deep/a.txt"), "a");
}

#[test]
fn a_name_that_leaves_the_folder_or_that_a_system_reads_differently_is_refused() {
    for name in [
        "../out",
        "a/../../out",
        "/out",
        "C:/out",
        "a\\..\\out",
        "a//b",
        "./a",
        "a:stream",
        "nul",
        "a/COM1.txt",
        "a.",
        "a ",
    ] {
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let archive = zip(&[(name, "x")]);
        assert!(unpack(archive.path(), &folder).is_err(), "{name}");
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1, "{name}");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "{name}");
    }
}

#[test]
fn names_that_differ_only_by_case_are_refused() {
    for names in [["a.txt", "A.txt"], ["Data/x", "data/y"]] {
        let folder = tempfile::tempdir().unwrap();
        let archive = zip(&names.map(|name| (name, "text")));
        assert!(unpack(archive.path(), folder.path()).is_err(), "{names:?}");
    }
}

#[test]
fn a_link_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
    zip.add_symlink("link", "../out", SimpleFileOptions::default())
        .unwrap();
    zip.finish().unwrap();
    assert!(unpack(file.path(), folder.path()).is_err());
}

#[test]
fn the_files_can_only_be_so_large_together() {
    let folder = tempfile::tempdir().unwrap();
    let archive = zip(&[("a", "12345"), ("b", "12345")]);
    assert!(unpack_limited(archive.path(), folder.path(), 9).is_err());
    let folder = tempfile::tempdir().unwrap();
    unpack_limited(archive.path(), folder.path(), 10).unwrap();
}
