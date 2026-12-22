use SideCell::{Conflict as InConflict, Gap, Line};

use super::*;
use crate::editor::side_lines::Sided;

/// The rows for `merged`, as what each pane shows: ours, the result, theirs. A line is its
/// number there, a gap `-`, and a conflict's rows are bracketed.
fn aligned(ours: &str, merged: &str, theirs: &str) -> Vec<String> {
    let merged = Rope::from_str(merged);
    let conflicts = model::conflicts(&merged);
    let sided = Sided::new(&merged, &conflicts, Some([ours, theirs]), None);
    let files = sided.files.as_ref().unwrap();
    let panes = Panes::new(&merged, &sided.conflicts, files, |_| false);
    let side = |cell: &SideCell| match cell {
        Gap => "-".to_owned(),
        Line(line) => (line + 1).to_string(),
        InConflict(SideLine::Own { line, in_file, .. }) => {
            let number = in_file.map_or("?".to_owned(), |number| (number + 1).to_string());
            format!("[{number}={}]", line + 1)
        }
        InConflict(_) => unreachable!("nothing is removed without a base"),
    };
    let rows = panes.rows.iter().zip(&panes.sides);
    rows.map(|(row, [ours, theirs])| {
        let result = match row {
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
    assert_eq!(rows, ["1 1 1", "[2=3] [] [2=5]", "- [] [3=6]", "3 8 4"]);
}

#[test]
fn a_conflict_with_an_empty_side_still_has_a_row() {
    let merged = "<<<<<<< HEAD\n=======\ntheirs\n>>>>>>> side\nb";
    assert_eq!(aligned("b", merged, "theirs\nb"), ["- [] [1=3]", "1 5 2"]);
    let neither = "<<<<<<< HEAD\n=======\n>>>>>>> side\nb";
    assert_eq!(aligned("b", neither, "b"), ["- [] -", "1 4 1"]);
}

#[test]
fn a_settled_conflict_lines_up_by_what_was_kept() {
    // Theirs first, then ours, as accepting both in that order leaves it.
    let rows = aligned("a\nours\nb", "a\ntheirs\nours\nb", "a\ntheirs\nb");
    assert_eq!(rows, ["1 1 1", "- 2 2", "2 3 -", "3 4 3"]);
}
