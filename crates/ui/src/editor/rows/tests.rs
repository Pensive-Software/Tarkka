use model::ChangedLines;

use super::*;
use crate::editor::side_lines::Sided;

/// Line 10 of 100 replaced by one line.
fn one_change() -> LineDiff {
    LineDiff {
        changes: vec![ChangedLines {
            old: 9..10,
            new: 9..10,
        }],
    }
}

fn folds(rows: &[Row]) -> Vec<(Range<usize>, bool, bool)> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Fold { lines, down, up } => Some((lines.clone(), *down, *up)),
            _ => None,
        })
        .collect()
}

#[test]
fn plain_shows_every_line_without_marks() {
    let rows = rows(&one_change(), 100, Mode::Plain, &[], None, &[]);
    assert_eq!(rows.len(), 100);
    assert!(
        rows.iter()
            .all(|row| matches!(row, Row::Line { added: false, .. }))
    );
}

#[test]
fn file_shows_every_line_and_the_removed_one() {
    let rows = rows(&one_change(), 100, Mode::File, &[], None, &[]);
    assert_eq!(rows.len(), 101);
    assert_eq!(
        rows[9],
        Row::Removed {
            line: 9,
            pair: Some(9)
        }
    );
    assert_eq!(
        rows[10],
        Row::Line {
            line: 9,
            added: true,
            pair: Some(9)
        }
    );
}

#[test]
fn changes_folds_all_but_three_lines_around_each_change() {
    let rows = rows(&one_change(), 100, Mode::Changes, &[], None, &[]);
    // Above the first change nothing grows downward into the fold, and below the last
    // nothing grows up. The first fold is short anyway.
    assert_eq!(folds(&rows), [(0..6, false, false), (13..100, true, false)]);
}

#[test]
fn revealed_lines_split_a_fold() {
    let revealed = std::slice::from_ref(&(13..33));
    let rows = rows(&one_change(), 100, Mode::Changes, revealed, None, &[]);
    assert_eq!(folds(&rows), [(0..6, false, false), (33..100, true, false)]);
}

#[test]
fn the_cursors_line_never_folds() {
    let rows = rows(&LineDiff::default(), 100, Mode::Changes, &[], Some(50), &[]);
    assert_eq!(folds(&rows), [(0..50, false, true), (51..100, true, false)]);
}

#[test]
fn a_fold_between_changes_grows_both_ways() {
    let diff = LineDiff {
        changes: vec![
            ChangedLines {
                old: 0..1,
                new: 0..1,
            },
            ChangedLines {
                old: 60..61,
                new: 60..61,
            },
        ],
    };
    let rows = rows(&diff, 100, Mode::Changes, &[], None, &[]);
    assert_eq!(folds(&rows)[0], (4..57, true, true));
}

#[test]
fn a_short_fold_only_shows_all() {
    let diff = LineDiff {
        changes: vec![
            ChangedLines {
                old: 0..1,
                new: 0..1,
            },
            ChangedLines {
                old: 20..21,
                new: 20..21,
            },
        ],
    };
    let rows = rows(&diff, 30, Mode::Changes, &[], None, &[]);
    assert_eq!(folds(&rows)[0], (4..17, false, false));
}

#[test]
fn a_diff_longer_than_the_text_is_clamped() {
    let diff = LineDiff {
        changes: vec![ChangedLines {
            old: 0..0,
            new: 0..50,
        }],
    };
    assert_eq!(rows(&diff, 10, Mode::File, &[], None, &[]).len(), 10);
}

/// Line 2 of 60 changed, then a conflict on lines 40 to 45 that the diff sees as two added
/// markers, a replaced line and an added marker.
fn conflicted() -> (LineDiff, Vec<SidedConflict>) {
    let mut lines = vec!["line"; 60];
    lines[40] = "<<<<<<< HEAD";
    lines[42] = "=======";
    lines[45] = ">>>>>>> side";
    let text = model::Rope::from_str(&lines.join("\n"));
    let conflicts = Sided::new(&text, &model::conflicts(&text), None, None).conflicts;
    let changed = |old: Range<usize>, new: Range<usize>| ChangedLines { old, new };
    let changes = vec![
        changed(2..3, 2..3),
        changed(40..40, 40..41),
        changed(41..42, 42..44),
        changed(43..43, 45..46),
    ];
    (LineDiff { changes }, conflicts)
}

#[test]
fn a_conflict_shows_as_its_sides_between_labels() {
    let (diff, conflicts) = conflicted();
    let rows = rows(&diff, 60, Mode::File, &[], None, &conflicts);
    let sided = |line, side| Row::Sided {
        line: SideLine::Own {
            line,
            in_file: None,
            added: false,
            pair: None,
        },
        conflict: 0,
        side,
    };
    let label = |side| Row::SideLabel { conflict: 0, side };
    // The removed line above line 2 shifts every row after it down one, and the one the diff
    // removed inside the conflict is left out.
    assert_eq!(
        rows[41..48],
        [
            label(ConflictSide::Ours),
            sided(41, ConflictSide::Ours),
            label(ConflictSide::Theirs),
            sided(43, ConflictSide::Theirs),
            sided(44, ConflictSide::Theirs),
            Row::ConflictEnd,
            Row::Line {
                line: 46,
                added: false,
                pair: None
            },
        ]
    );
    assert_eq!(rows.len(), 61);
}

#[test]
fn a_conflict_never_folds_and_plain_shows_its_markers() {
    let (_, conflicts) = conflicted();
    let unchanged = LineDiff::default();
    let rows_in = |mode| rows(&unchanged, 60, mode, &[], None, &conflicts);
    assert_eq!(
        folds(&rows_in(Mode::Changes)),
        [(0..40, false, true), (46..60, false, false)]
    );
    assert!(
        rows_in(Mode::Plain)
            .iter()
            .all(|row| matches!(row, Row::Line { .. }))
    );
}
