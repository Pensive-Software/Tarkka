use super::*;

fn line(line: usize, added: bool) -> editor::Row {
    editor::Row::Line {
        line,
        added,
        pair: None,
    }
}

#[test]
fn a_change_ends_at_an_unchanged_line_and_at_its_file() {
    let removed = editor::Row::Removed {
        line: 1,
        pair: None,
    };
    let lines = Lines::new(&[
        Body::Code(vec![
            line(0, false),
            removed,
            line(1, true),
            line(2, false),
            line(3, true),
        ]),
        Body::Code(vec![line(0, true)]),
        Body::Note(NoLines::Moved),
    ]);
    let changes: Vec<_> = lines
        .changes
        .iter()
        .map(|change| (change.file, change.rows.clone()))
        .collect();
    assert_eq!(changes, [(0, 2..4), (0, 5..6), (1, 7..8), (2, 9..10)]);
    assert_eq!(lines.changes_in(0), 0..2);
    assert_eq!(lines.changed_in(1), 3..4);
    assert_eq!(lines.header(2), 8);
    assert_eq!(lines.changed(), 5);
}

#[test]
fn a_file_with_nothing_changed_has_a_header_and_no_change() {
    let lines = Lines::new(&[Body::Code(Vec::new())]);
    assert_eq!(lines.rows.len(), 1);
    assert!(lines.changes.is_empty());
}
