use super::*;

fn found(text: &str) -> Vec<Conflict> {
    conflicts(&Rope::from_str(text))
}

#[test]
fn a_conflict_has_a_side_under_each_marker() {
    let found = found("a\n<<<<<<< HEAD\nours\n=======\ntheirs\nmore\n>>>>>>> master\nb\n");
    let [conflict] = found.as_slice() else {
        panic!("expected one conflict, found {found:?}");
    };
    assert_eq!(conflict.lines(), 1..7);
    assert_eq!(conflict.side(ConflictSide::Ours), 2..3);
    assert_eq!(conflict.side(ConflictSide::Theirs), 4..6);
    assert!(conflict.side(ConflictSide::Base).is_empty());
    assert_eq!(conflict.label(ConflictSide::Ours), "HEAD");
    assert_eq!(conflict.label(ConflictSide::Theirs), "master");
    assert_eq!(conflict.side_of(5), Some(ConflictSide::Theirs));
    assert_eq!(conflict.side_of(3), None);
    assert_eq!(conflict.marker_of(3), Some(ConflictSide::Theirs));
    assert_eq!(conflict.marker_of(6), None);
}

#[test]
fn the_diff3_style_adds_what_both_started_from() {
    let found = found("<<<<<<< HEAD\no\n||||||| 1d0c7be\nb\n=======\nt\n>>>>>>> side");
    assert_eq!(found[0].marker(ConflictSide::Base), Some(2));
    assert_eq!(found[0].side(ConflictSide::Ours), 1..2);
    assert_eq!(found[0].side(ConflictSide::Base), 3..4);
    assert_eq!(found[0].label(ConflictSide::Base), "1d0c7be");
    assert_eq!(found[0].end(), 6);
}

#[test]
fn a_side_can_be_empty_and_line_endings_can_be_crlf() {
    let found = found("<<<<<<< HEAD\r\n=======\r\ntheirs\r\n>>>>>>> side\r\n");
    assert!(found[0].side(ConflictSide::Ours).is_empty());
    assert_eq!(found[0].side(ConflictSide::Theirs), 2..3);
    assert_eq!(found[0].label(ConflictSide::Theirs), "side");
}

#[test]
fn markers_that_dont_make_a_conflict_are_text() {
    // A Markdown heading's underline, a marker with no end, and ones of other lengths, indented or
    // out of order.
    assert!(found("Title\n=======\ntext\n").is_empty());
    assert!(found("<<<<<<< HEAD\nours\n=======\ntheirs\n").is_empty());
    assert!(found("<<<<<<<< HEAD\n=======\n>>>>>>> side\n").is_empty());
    assert!(found(" <<<<<<< HEAD\n=======\n>>>>>>> side\n").is_empty());
    assert!(found(">>>>>>> side\n=======\n<<<<<<< HEAD\n").is_empty());
}

#[test]
fn markers_can_be_longer_as_when_each_side_renamed_the_file() {
    let found = found("a\n<<<<<<<< HEAD:b.txt\nours\n========\ntheirs\n>>>>>>>> side:c.txt\n");
    assert_eq!(found[0].lines(), 1..6);
    assert_eq!(found[0].label(ConflictSide::Ours), "HEAD:b.txt");
    assert_eq!(found[0].label(ConflictSide::Theirs), "side:c.txt");
}

#[test]
fn a_conflict_in_what_both_started_from_is_part_of_the_base() {
    // As Git leaves it when both sides had already merged each other.
    let base = "<<<<<<<<< one\n1\n=========\n2\n>>>>>>>>> two\n";
    let found = found(&format!(
        "<<<<<<< HEAD\no\n||||||| base\n{base}=======\nt\n>>>>>>> side\n"
    ));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].side(ConflictSide::Base), 3..8);
    assert_eq!(found[0].side(ConflictSide::Theirs), 9..10);
}

#[test]
fn a_marker_left_behind_doesnt_hide_the_conflict_after_it() {
    let left = "<<<<<<< HEAD\n";
    let found = found(&format!(
        "{left}<<<<<<<< HEAD\na\n========\nb\n>>>>>>>> side\n"
    ));
    assert_eq!(found[0].lines(), 1..6);
}

#[test]
fn markers_of_another_length_inside_a_conflict_are_its_sides_text() {
    let left = "<<<<<<< x\n";
    let whole = "<<<<<<< x\n1\n=======\n2\n>>>>>>> y\n";
    for (ours, theirs) in [(left, ""), ("", left), (whole, ""), ("", whole)] {
        let text = format!("<<<<<<<< HEAD\n{ours}========\n{theirs}>>>>>>>> side\n");
        let found = found(&text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].lines(), 0..text.lines().count(), "{text}");
    }
}

#[test]
fn markers_outside_a_whole_conflict_are_strays_but_an_underline_isnt() {
    let whole = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> side\n";
    let stray = |text: &str| stray_markers(&Rope::from_str(text));
    assert!(stray("Title\n=======\n").is_empty());
    assert_eq!(stray("Title\n=======\ntheirs\n>>>>>>> side\n"), [1, 3]);
    assert_eq!(stray("<<<<<<< HEAD\nours\n=======\n"), [0, 2]);
    assert_eq!(
        stray(&format!(
            ">>>>>>> side\n{whole}a\n||||||| base\n{whole}<<<<<<<< HEAD:b.txt"
        )),
        [0, 7, 13]
    );
}

#[test]
fn an_underline_inside_theirs_stays_in_it() {
    let found = found("<<<<<<< HEAD\nours\n=======\nTitle\n=======\n>>>>>>> side\n");
    assert_eq!(found[0].side(ConflictSide::Theirs), 3..5);
}

#[test]
fn taking_a_side_leaves_its_lines_where_each_conflict_was() {
    let text = Rope::from_str("a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\nb");
    assert_eq!(taking(&text, ConflictSide::Ours), "a\nours\nb");
    assert_eq!(taking(&text, ConflictSide::Theirs), "a\ntheirs\nb");
    assert_eq!(
        taking(&Rope::from_str("plain\n"), ConflictSide::Ours),
        "plain\n"
    );
}

#[test]
fn each_conflict_is_found() {
    let one = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> side\n";
    let found = found(&format!("{one}between\n{one}"));
    assert_eq!(
        found.iter().map(Conflict::lines).collect::<Vec<_>>(),
        [0..5, 6..11]
    );
}
