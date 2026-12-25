use Answer::{Accepted, Dismissed};
use ConflictSide::{Ours, Theirs};

use super::*;

const ONE: &str = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\n";

/// The conflicts in `text`, before any has an answer.
pub(crate) fn found(text: &str) -> (Conflicts, Rope) {
    let text = Rope::from_str(text);
    let mut conflicts = Conflicts::default();
    conflicts.set_conflicted(true, false);
    conflicts.find(Some(&text), Shown::Sides);
    (conflicts, text)
}

/// Replaces `old` with `with`, as the document does, and tells `conflicts`.
fn edit(conflicts: &mut Conflicts, text: &mut Rope, old: Range<usize>, with: &str) {
    text.remove(text.byte_to_char(old.start)..text.byte_to_char(old.end));
    text.insert(text.byte_to_char(old.start), with);
    let new = old.start..old.start + with.len();
    conflicts.follow(&[(old, new)], conflicts.followed + 1);
    conflicts.find(Some(text), Shown::Sides);
}

/// Gives a side of the `conflict`th that shows its `answer`, with the edit that takes.
fn give(
    conflicts: &mut Conflicts,
    text: &mut Rope,
    conflict: usize,
    (side, answer): (ConflictSide, Option<Answer>),
) {
    if let Some((old, with)) = conflicts.give(conflict, (side, answer), false, text) {
        edit(conflicts, text, old, &with);
    }
    assert_eq!(conflicts.answer(conflict, side), answer);
}

/// Gives the `conflict`th's sides `answers` in that order, which settles it.
pub(crate) fn settle(
    conflicts: &mut Conflicts,
    text: &mut Rope,
    conflict: usize,
    answers: [(ConflictSide, Answer); 2],
) {
    for (side, answer) in answers {
        assert_eq!(conflicts.outcome(conflict), None);
        give(conflicts, text, conflict, (side, Some(answer)));
    }
    assert!(conflicts.outcome(conflict).is_some());
}

/// The text once its only conflict's sides get `answers` in that order, and the lines each side
/// left in it.
fn settled(answers: [(ConflictSide, Answer); 2]) -> (String, [Option<Range<usize>>; 2]) {
    let (mut conflicts, mut text) = found(&format!("a\n{ONE}b\n"));
    settle(&mut conflicts, &mut text, 0, answers);
    let landed = conflicts.framed()[0].landed.clone();
    (text.to_string(), landed.expect("it's settled"))
}

#[test]
fn the_accepted_sides_land_in_the_order_they_were_answered() {
    let both = settled([(Theirs, Accepted), (Ours, Accepted)]);
    let text = "a\ntheirs\nours\nb\n".to_owned();
    assert_eq!(both, (text, [Some(2..3), Some(1..2)]));
    let both = settled([(Ours, Accepted), (Theirs, Accepted)]);
    let text = "a\nours\ntheirs\nb\n".to_owned();
    assert_eq!(both, (text, [Some(1..2), Some(2..3)]));
    let ours = settled([(Theirs, Dismissed), (Ours, Accepted)]);
    assert_eq!(ours, ("a\nours\nb\n".to_owned(), [Some(1..2), None]));
    let neither = settled([(Ours, Dismissed), (Theirs, Dismissed)]);
    assert_eq!(neither, ("a\nb\n".to_owned(), [None, None]));
}

#[test]
fn an_answer_stays_with_its_conflict_while_the_text_around_it_changes() {
    // Three that read the same, so only where each one is tells them apart.
    let (mut conflicts, mut text) = found(&format!("{ONE}{ONE}{ONE}"));
    give(&mut conflicts, &mut text, 1, (Theirs, Some(Dismissed)));
    let neither = [(Ours, Dismissed), (Theirs, Dismissed)];
    settle(&mut conflicts, &mut text, 0, neither);
    edit(&mut conflicts, &mut text, 0..0, "above\n");
    let end = text.len_bytes();
    edit(&mut conflicts, &mut text, end..end, "below\n");

    let theirs = [0, 1, 2].map(|nth| conflicts.answer(nth, Theirs));
    assert_eq!(theirs, [Some(Dismissed), Some(Dismissed), None]);
    let left = conflicts.framed().iter().map(|it| it.landed.is_none());
    assert_eq!(left.collect::<Vec<_>>(), [false, true, true]);
}

#[test]
fn an_edit_inside_a_conflict_asks_for_its_answer_again() {
    let (mut conflicts, mut text) = found(&format!("a\n{ONE}"));
    give(&mut conflicts, &mut text, 0, (Ours, Some(Accepted)));
    let ours = text.to_string().find("ours").unwrap();
    edit(&mut conflicts, &mut text, ours..ours, "all of ");
    assert_eq!(conflicts.all().len(), 1);
    assert_eq!(conflicts.answer(0, Ours), None);
}

#[test]
fn taking_an_answer_back_brings_the_conflict_back_as_it_was() {
    let conflicted = format!("{ONE}{ONE}b\n");
    let (mut conflicts, mut text) = found(&conflicted);
    let neither = [(Ours, Dismissed), (Theirs, Dismissed)];
    // Both leave nothing at the same place, where only their order tells them apart.
    settle(&mut conflicts, &mut text, 0, neither);
    settle(&mut conflicts, &mut text, 1, neither);
    assert_eq!(text.to_string(), "b\n");

    give(&mut conflicts, &mut text, 1, (Theirs, None));
    assert_eq!(text.to_string(), format!("{ONE}b\n"));
    assert_eq!(conflicts.answer(1, Ours), Some(Dismissed));
    assert_eq!(conflicts.outcome(0), Some(Dismissed));
    give(&mut conflicts, &mut text, 0, (Ours, None));
    assert_eq!(text.to_string(), conflicted);
    assert_eq!(conflicts.answer(0, Theirs), Some(Dismissed));
}

/// Types `own` on a line over the `conflict`th that shows, as its result takes text.
pub(crate) fn type_over(
    conflicts: &mut Conflicts,
    text: &mut Rope,
    conflict: usize,
    own: &'static str,
) {
    let at = text.line_to_byte(conflicts.framed()[conflict].lines.start);
    conflicts.slot(conflict, text);
    edit(conflicts, text, at..at, &format!("{own}\n"));
}

#[test]
fn own_text_stays_with_its_conflict_when_one_right_above_changes() {
    let (mut conflicts, mut text) = found(&format!("{ONE}{ONE}"));
    type_over(&mut conflicts, &mut text, 1, "mine");
    let own = |conflicts: &Conflicts| {
        let framed = conflicts.framed().iter();
        framed.map(Framed::own_lines).collect::<Vec<_>>()
    };
    // Nothing is left of the first, so the second's own text starts where the first was.
    let neither = [(Ours, Dismissed), (Theirs, Dismissed)];
    settle(&mut conflicts, &mut text, 0, neither);
    assert_eq!(text.to_string(), format!("mine\n{ONE}"));
    assert_eq!(own(&conflicts), [0, 1]);
    // An undo puts the first back there.
    edit(&mut conflicts, &mut text, 0..0, ONE);
    assert_eq!(own(&conflicts), [0, 1]);
    assert_eq!(conflicts.outcome(0), None);

    settle(&mut conflicts, &mut text, 1, neither);
    assert_eq!(text.to_string(), format!("{ONE}mine\n"));
    assert_eq!(own(&conflicts), [0, 1]);
}

#[test]
fn a_settled_conflict_follows_edits_in_it_until_one_joins_its_edge() {
    let (mut conflicts, mut text) = found(&format!("a\n{ONE}b\n"));
    let both = [(Ours, Accepted), (Theirs, Accepted)];
    settle(&mut conflicts, &mut text, 0, both);
    let landed = |conflicts: &Conflicts| conflicts.framed()[0].landed.clone();
    // At the start of the first line, then a new line under it.
    edit(&mut conflicts, &mut text, 2..2, "all of ");
    let end = "a\nall of ours".len();
    edit(&mut conflicts, &mut text, end..end, "\nmore");
    assert_eq!(landed(&conflicts), Some([Some(1..3), Some(3..4)]));
    // Joining the line after it onto its last one leaves no telling where it ends.
    let end = "a\nall of ours\nmore\ntheirs".len();
    edit(&mut conflicts, &mut text, end..end + 1, "");
    assert!(conflicts.framed().is_empty());
}

#[test]
fn a_line_typed_under_a_conflict_that_ended_the_file_forgets_it() {
    // Its text can't go back without a line break, which would join the new line onto a marker.
    let (mut conflicts, mut text) = found(ONE.trim_end());
    settle(
        &mut conflicts,
        &mut text,
        0,
        [(Ours, Accepted), (Theirs, Dismissed)],
    );
    assert_eq!(conflicts.framed().len(), 1);
    let end = text.len_bytes();
    edit(&mut conflicts, &mut text, end..end, "more\n");
    assert!(conflicts.framed().is_empty());
}

#[test]
fn marker_lines_are_told_from_a_sides_lines() {
    let (conflicts, _) = found(&format!("a\n{ONE}b\n"));
    let markers: Vec<_> = (0..7).filter(|line| conflicts.is_marker(*line)).collect();
    assert_eq!(markers, [1, 3, 5]);
}
