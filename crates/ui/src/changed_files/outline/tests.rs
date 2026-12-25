use model::list_order;

use super::*;

fn tree_of(paths: &[PathBuf]) -> Vec<Entry> {
    entries(FileLayout::Tree, paths.iter().map(PathBuf::as_path))
}

/// `paths` sorted, as the list draws them with every folder open.
fn drawn(paths: &[&str]) -> Vec<String> {
    let mut paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    paths.sort_by_cached_key(|path| list_order(path));
    tree_of(&paths)
        .iter()
        .map(|entry| {
            let indent = "  ".repeat(entry.depth());
            match entry {
                Entry::Folder(folder) => {
                    format!("{indent}{}/ {}", folder.name, folder.files.len())
                }
                Entry::File { index, .. } => {
                    format!("{indent}{}", paths[*index].file_name().unwrap().display())
                }
            }
        })
        .collect()
}

#[test]
fn the_folder_nearly_every_file_is_in_is_left_out() {
    assert_eq!(
        drawn(&[
            "app/src/view/row.rs",
            "app/src/view/list.rs",
            "app/src/view/deep/er/one.rs",
            "app/src/model.rs",
            "app/src/data/read.rs",
            "app/src/data/write.rs",
            "app/src/data/parse.rs",
            "app/src/data/sort.rs",
            "app/tests/rows.rs",
            "Cargo.toml",
        ]),
        [
            "Top level/ 1",
            "  Cargo.toml",
            "app/src/ 1",
            "  model.rs",
            "data/ 4",
            "  parse.rs",
            "  read.rs",
            "  sort.rs",
            "  write.rs",
            "view/ 3",
            "  list.rs",
            "  row.rs",
            "  deep/er/ 1",
            "    one.rs",
            "app/tests/ 1",
            "  rows.rs",
        ]
    );
}

#[test]
fn a_folder_with_the_same_name_as_one_outside_the_shared_folder_stays_its_own() {
    assert_eq!(
        drawn(&[
            "docs/a.md",
            "src/docs/b.rs",
            "src/docs/c.rs",
            "src/docs/d.rs",
            "src/ui/e.rs",
            "src/ui/f.rs",
        ]),
        [
            "docs/ 1", "  a.md", "docs/ 3", "  b.rs", "  c.rs", "  d.rs", "ui/ 2", "  e.rs",
            "  f.rs",
        ]
    );
}

#[test]
fn files_in_one_folder_are_listed_under_its_path() {
    assert_eq!(drawn(&["a/b/one.rs"]), ["a/b/ 1", "  one.rs"]);
}

#[test]
fn a_closed_folder_hides_what_is_in_it() {
    let paths: Vec<PathBuf> = ["a/b/one.rs", "a/two.rs", "c/three.rs"]
        .map(PathBuf::from)
        .into();
    let mut paths = paths;
    paths.sort_by_cached_key(|path| list_order(path));
    let entries = tree_of(&paths);
    let shown = shown(&entries, |folder| folder.path != Path::new("a"));
    let names: Vec<_> = shown
        .into_iter()
        .map(|index| match &entries[index] {
            Entry::Folder(folder) => folder.name.clone(),
            Entry::File { index, .. } => paths[*index].display().to_string(),
        })
        .collect();
    assert_eq!(names, ["a", "c", "c/three.rs"]);
}

#[test]
fn only_the_folders_down_to_the_file_being_read_are_open() {
    let paths: Vec<PathBuf> = ["a/b/one.rs", "a/two.rs", "c/three.rs"]
        .map(PathBuf::from)
        .into();
    let mut paths = paths;
    paths.sort_by_cached_key(|path| list_order(path));
    let entries = tree_of(&paths);
    let file = |name: &str| paths.iter().position(|path| path.ends_with(name));
    let open = |reading: &str, toggled: &Toggled| -> Vec<String> {
        let folders = entries.iter().filter_map(|entry| match entry {
            Entry::Folder(folder) => Some(folder),
            Entry::File { .. } => None,
        });
        folders
            .filter(|folder| folder.is_open(file(reading), toggled))
            .map(|folder| folder.name.clone())
            .collect()
    };
    let mut toggled = Toggled::new();
    assert_eq!(open("one.rs", &toggled), ["a", "b"]);
    assert_eq!(open("two.rs", &toggled), ["a"]);
    assert_eq!(open("three.rs", &toggled), ["c"]);

    // One the user opened stays open until reading has been in it and left.
    toggled.insert("c".into(), true);
    moved(&entries, file("one.rs"), file("two.rs"), &mut toggled);
    assert_eq!(open("two.rs", &toggled), ["a", "c"]);
    moved(&entries, file("two.rs"), file("three.rs"), &mut toggled);
    moved(&entries, file("three.rs"), file("two.rs"), &mut toggled);
    assert_eq!(open("two.rs", &toggled), ["a"]);
}
