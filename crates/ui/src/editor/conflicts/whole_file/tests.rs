use super::*;

#[test]
fn no_line_of_the_file_is_taken_for_a_marker() {
    let rule = "=".repeat(80);
    let kept = format!("{rule}\n<<<<<<< ours\n{rule}\n>>>>>>> theirs");
    for deleted in [ConflictSide::Ours, ConflictSide::Theirs] {
        let whole = WholeFile::new(deleted, &Rope::from(kept.as_str()));
        let lines = |side| whole.conflict.side(side).len();
        assert_eq!(lines(deleted), 0);
        assert_eq!(lines(WholeFile::taken(deleted, Answer::Dismissed)), 4);
    }
}
