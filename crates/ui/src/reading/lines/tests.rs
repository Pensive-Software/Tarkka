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
    let bodies = [
        Body::Code(vec![
            line(0, false),
            removed,
            line(1, true),
            line(2, false),
            line(3, true),
        ]),
        Body::Code(vec![line(0, true)]),
        Body::Note(NoLines::Moved),
    ];
    let lines = Lines::new(&bodies, []);
    let changes: Vec<_> = lines
        .changes
        .iter()
        .map(|change| (change.file, change.rows.clone()))
        .collect();
    assert_eq!(changes, [(0, 2..4), (0, 5..6), (1, 7..8), (2, 9..10)]);
    assert_eq!(lines.changes_in(0), 0..2);
    assert_eq!(lines.header(2), 8);
    let changed: Vec<_> = lines.rows.iter().filter_map(|row| row.changed).collect();
    assert_eq!(changed, [0, 1, 2, 0, 0]);
    assert_eq!(bodies.each_ref().map(Body::changed), [3, 1, 1]);
}

#[test]
fn a_file_with_nothing_changed_has_a_header_and_no_change() {
    let lines = Lines::new(&[Body::Code(Vec::new())], []);
    assert_eq!(lines.rows.len(), 1);
    assert!(lines.changes.is_empty());
}

#[test]
fn a_comment_goes_under_its_line_without_splitting_the_change() {
    let body = Body::Code(vec![line(0, true), line(1, true), line(2, false)]);
    let under = Under {
        file: 0,
        line: DiffLine::New(0),
        kind: RowKind::Comment(7),
    };
    let lines = Lines::new([&body], [under]);
    assert_eq!(lines.rows[2].kind, RowKind::Comment(7));
    assert_eq!(lines.changes.len(), 1);
    assert_eq!(lines.changes[0].rows, 1..4);
    assert_eq!(lines.rows[3].changed, Some(1));
    assert_eq!(lines.row_of(0, DiffLine::New(1)), Some(3));
}
