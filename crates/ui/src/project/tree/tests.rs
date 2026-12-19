use super::*;

fn rows_of(paths: &[&str], shape: &Shape) -> Vec<(usize, String)> {
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    rows(paths.iter().map(|path| Entry::file(path)), shape)
        .into_iter()
        .map(|row| (row.depth, row.name))
        .collect()
}

fn expected(rows: &[(usize, &str)]) -> Vec<(usize, String)> {
    rows.iter()
        .map(|(depth, name)| (*depth, name.to_string()))
        .collect()
}

const AS_GIVEN: Shape = Shape {
    open: Open::All,
    fold: true,
    sort: None,
};

#[test]
fn a_chain_of_single_child_folders_folds_into_one_row() {
    let paths = ["crates/ui/src/lib.rs", "crates/ui/Cargo.toml"];
    assert_eq!(
        rows_of(&paths, &AS_GIVEN),
        expected(&[
            (0, "crates/ui"),
            (1, "src"),
            (2, "lib.rs"),
            (1, "Cargo.toml")
        ])
    );
    let unfolded = Shape {
        fold: false,
        ..AS_GIVEN
    };
    assert_eq!(
        rows_of(&paths, &unfolded)[..2],
        expected(&[(0, "crates"), (1, "ui")])
    );
}

#[test]
fn a_folder_with_siblings_keeps_its_own_row() {
    let paths = [
        "crates/ui/src/root.rs",
        "crates/theme/src/colors.rs",
        "docs/design.md",
    ];
    assert_eq!(
        rows_of(&paths, &AS_GIVEN),
        expected(&[
            (0, "crates"),
            (1, "ui/src"),
            (2, "root.rs"),
            (1, "theme/src"),
            (2, "colors.rs"),
            (0, "docs"),
            (1, "design.md"),
        ])
    );
}

#[test]
fn nothing_sorts_without_a_sort() {
    assert_eq!(
        rows_of(
            &["src/palette.rs", "src/palette/row.rs", "README.md"],
            &AS_GIVEN
        ),
        expected(&[
            (0, "src"),
            (1, "palette.rs"),
            (1, "palette"),
            (2, "row.rs"),
            (0, "README.md"),
        ])
    );
}

#[test]
fn folders_first_puts_folders_above_files_and_closed_folders_hide_their_contents() {
    let open = HashSet::from([PathBuf::from("src")]);
    let shape = Shape {
        open: Open::Only(&open),
        fold: true,
        sort: Some(Sort::FoldersFirst),
    };
    let paths = [
        "README.md",
        "src/lib.rs",
        "src/a.rs",
        "docs/b.md",
        "Cargo.toml",
    ];
    assert_eq!(
        rows_of(&paths, &shape),
        expected(&[
            (0, "docs"),
            (0, "src"),
            (1, "a.rs"),
            (1, "lib.rs"),
            (0, "Cargo.toml"),
            (0, "README.md"),
        ])
    );
}

#[test]
fn mixed_sorts_folders_among_files() {
    let shape = Shape {
        sort: Some(Sort::Mixed),
        ..AS_GIVEN
    };
    assert_eq!(
        rows_of(&["b.rs", "a/x.rs", "c.rs"], &shape),
        expected(&[(0, "a"), (1, "x.rs"), (0, "b.rs"), (0, "c.rs")])
    );
}

#[test]
fn a_file_row_points_back_at_its_entry() {
    let paths = [PathBuf::from("b.rs"), PathBuf::from("a/x.rs")];
    let kinds: Vec<_> = rows(paths.iter().map(|path| Entry::file(path)), &AS_GIVEN)
        .into_iter()
        .map(|row| row.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            RowKind::File { index: 0 },
            RowKind::Folder {
                open: true,
                openable: true
            },
            RowKind::File { index: 1 },
        ]
    );
}
