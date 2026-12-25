use SideCell::{Conflict as InConflict, Gap, Line};

use super::*;
use crate::editor::{
    conflicts::{
        Conflicts, Shown,
        tests::{found, settle, type_over},
    },
    side_lines::Sided,
};

/// The rows for `merged`, as what each pane shows: ours, the result, theirs. A line is its
/// number there, a gap `-`, and a conflict's rows are bracketed.
fn aligned(ours: &str, merged: &str, theirs: &str) -> Vec<String> {
    let (conflicts, text) = found(merged);
    shown(ours, &conflicts, &text, theirs)
}

/// Takes a text whose `conflicts` can have been settled, unlike [`aligned`].
fn shown(ours: &str, conflicts: &Conflicts, text: &Rope, theirs: &str) -> Vec<String> {
    let files = Some([ours, theirs]);
    let sided = Sided::new(text, conflicts.unsettled(), conflicts.framed(), files, None);
    let files = sided.files.as_ref().unwrap();
    let panes = Panes::new(text, &sided.conflicts, files, |_| false);
    let side = |cell: &SideCell| match cell {
        Gap => "-".to_owned(),
        Line(line) => (line + 1).to_string(),
        InConflict(SideLine::Own { line, in_file, .. }) => {
            let number = in_file.map_or("?".to_owned(), |number| (number + 1).to_string());
            format!("[{number}={}]", line + 1)
        }
        InConflict(_) => unreachable!("nothing is removed without a base"),
    };
    let rows = panes.rows.iter().zip(&panes.sides).enumerate();
    rows.map(|(index, (row, [ours, theirs]))| {
        let result = match row {
            Row::Bar { conflict } => {
                let band = panes.in_band(index).unwrap();
                assert_eq!((band.conflict, band.down), (*conflict, 0));
                return format!("bar {conflict}");
            }
            Row::Line { line, .. } => (line + 1).to_string(),
            Row::Band { .. } => "[]".to_owned(),
            _ => "-".to_owned(),
        };
        format!("{} {result} {}", side(ours), side(theirs))
    })
    .collect()
}

#[test]
fn unchanged_lines_sit_beside_each_other() {
    assert_eq!(
        aligned("a\nb\n", "a\nb\n", "a\nb\n"),
        ["1 1 1", "2 2 2", "- 3 -"]
    );
}

#[test]
fn what_merged_in_cleanly_from_one_side_leaves_a_gap_on_the_other() {
    // Theirs added a line at the top and dropped the last, which ours still has.
    let rows = aligned("a\nb\nc", "new\na\nb", "new\na\nb");
    assert_eq!(rows, ["- 1 1", "1 2 2", "2 3 3", "3 - -"]);
}

#[test]
fn a_conflict_is_a_band_with_each_side_from_its_top() {
    let merged = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\nmore\n>>>>>>> side\nb";
    let rows = aligned("a\nours\nb", merged, "a\ntheirs\nmore\nb");
    assert_eq!(
        rows,
        ["1 1 1", "bar 0", "[2=3] [] [2=5]", "- [] [3=6]", "3 8 4"]
    );
}

#[test]
fn a_conflict_with_an_empty_side_still_has_a_row() {
    let merged = "<<<<<<< HEAD\n=======\ntheirs\n>>>>>>> side\nb";
    assert_eq!(
        aligned("b", merged, "theirs\nb"),
        ["bar 0", "- [] [1=3]", "1 5 2"]
    );
    let neither = "<<<<<<< HEAD\n=======\n>>>>>>> side\nb";
    assert_eq!(aligned("b", neither, "b"), ["bar 0", "- [] -", "1 4 1"]);
}

#[test]
fn a_settled_conflict_keeps_its_sides_beside_what_it_left() {
    use components::Answer::{Accepted, Dismissed};
    use model::ConflictSide::{Ours, Theirs};

    let conflict = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\n";
    let merged = format!("a\n{conflict}b\n{conflict}");
    let (ours, theirs) = ("a\nours\nb\nours\n", "a\ntheirs\nb\ntheirs\n");
    let (mut conflicts, mut text) = found(&merged);
    let theirs_first = [(Theirs, Accepted), (Ours, Accepted)];
    settle(&mut conflicts, &mut text, 0, theirs_first);
    // The last conflict leaves nothing, at the end of the text.
    let neither = [(Ours, Dismissed), (Theirs, Dismissed)];
    settle(&mut conflicts, &mut text, 1, neither);
    assert_eq!(
        shown(ours, &conflicts, &text, theirs),
        [
            "1 1 1",
            "bar 0",
            "[2=3] 2 [2=5]",
            "- 3 -",
            "3 4 3",
            "bar 1",
            "[4=9] [] [4=11]",
            "- 5 -"
        ]
    );
}

#[test]
fn own_text_starts_the_band_and_keeps_the_lines_beside_it() {
    use components::Answer::Accepted;
    use model::ConflictSide::Ours;

    let (ours, theirs) = ("a\nours\nb", "a\ntheirs\nb");
    let merged = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\nb";
    let (mut conflicts, mut text) = found(merged);
    type_over(&mut conflicts, &mut text, 0, "mine");
    let rows = shown(ours, &conflicts, &text, theirs);
    assert_eq!(rows, ["1 1 1", "bar 0", "[2=3] 2 [2=5]", "3 8 3"]);
    // Ours goes under it, on a row of its own though no side has one there.
    conflicts.give(0, (Ours, Some(Accepted)), false, &text);
    conflicts.find(Some(&text), Shown::Sides);
    let rows = shown(ours, &conflicts, &text, theirs);
    assert_eq!(rows, ["1 1 1", "bar 0", "[2=3] 2 [2=5]", "- [] -", "3 8 3"]);
}

#[test]
fn a_side_with_nothing_in_a_conflict_keeps_its_place_around_it() {
    // Ours lost its line above the conflict to a clean merge and has none in it.
    let merged = "<<<<<<< HEAD\n=======\ntheirs\n>>>>>>> side\nb";
    assert_eq!(
        aligned("gone\nb", merged, "theirs\nb"),
        ["1 - -", "bar 0", "- [] [1=3]", "2 5 2"]
    );
}
