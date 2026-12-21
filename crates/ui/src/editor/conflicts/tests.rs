use Answer::{Accepted, Dismissed};
use ConflictSide::{Ours, Theirs};

use super::*;

const ONE: &str = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\n";

fn found(text: &str) -> (Conflicts, Rope) {
    let text = Rope::from_str(text);
    let mut conflicts = Conflicts::default();
    conflicts.find(Some(&text));
    (conflicts, text)
}

/// Replaces `old` with `with`, as the document does, and tells `conflicts`.
fn edit(conflicts: &mut Conflicts, text: &mut Rope, old: Range<usize>, with: &str) {
    text.remove(text.byte_to_char(old.start)..text.byte_to_char(old.end));
    text.insert(text.byte_to_char(old.start), with);
    conflicts.follow(&old, &(old.start..old.start + with.len()));
    conflicts.find(Some(text));
}

/// Gives the `conflict`th's sides `answers` in that order, and settles it.
fn settle(
    conflicts: &mut Conflicts,
    text: &mut Rope,
    conflict: usize,
    answers: [(ConflictSide, Answer); 2],
) {
    let [(first, first_answer), (second, second_answer)] = answers;
    assert_eq!(conflicts.give(conflict, first, first_answer, text), None);
    assert_eq!(conflicts.answer(conflict, first), Some(first_answer));
    let settled = conflicts.give(conflict, second, second_answer, text);
    let (old, with) = settled.expect("the second answer settles it");
    edit(conflicts, text, old, &with);
}

/// The text once the only conflict's sides get `answers` in that order.
fn settled(answers: [(ConflictSide, Answer); 2]) -> String {
    let (mut conflicts, mut text) = found(&format!("a\n{ONE}b\n"));
    settle(&mut conflicts, &mut text, 0, answers);
    text.to_string()
}

#[test]
fn the_accepted_sides_land_in_the_order_they_were_answered() {
    let both = [(Theirs, Accepted), (Ours, Accepted)];
    assert_eq!(settled(both), "a\ntheirs\nours\nb\n");
    let both = [(Ours, Accepted), (Theirs, Accepted)];
    assert_eq!(settled(both), "a\nours\ntheirs\nb\n");
    let ours = [(Theirs, Dismissed), (Ours, Accepted)];
    assert_eq!(settled(ours), "a\nours\nb\n");
    let neither = [(Ours, Dismissed), (Theirs, Dismissed)];
    assert_eq!(settled(neither), "a\nb\n");
}

#[test]
fn an_answer_stays_with_its_conflict_while_the_text_around_it_changes() {
    // Three that read the same, so only where each one is tells them apart.
    let (mut conflicts, mut text) = found(&format!("{ONE}{ONE}{ONE}"));
    conflicts.give(1, Theirs, Dismissed, &text);
    assert_eq!(conflicts.answer(0, Theirs), None);
    assert_eq!(conflicts.answer(2, Theirs), None);

    let answers = [(Ours, Accepted), (Theirs, Dismissed)];
    settle(&mut conflicts, &mut text, 0, answers);
    assert_eq!(conflicts.answer(0, Theirs), Some(Dismissed));
    assert_eq!(conflicts.answer(0, Ours), None);
    assert_eq!(conflicts.answer(1, Theirs), None);

    edit(&mut conflicts, &mut text, 0..0, "above\n");
    let end = text.len_bytes();
    edit(&mut conflicts, &mut text, end..end, "below\n");
    assert_eq!(conflicts.answer(0, Theirs), Some(Dismissed));
}

#[test]
fn an_edit_inside_a_conflict_asks_for_its_answer_again() {
    let (mut conflicts, mut text) = found(&format!("a\n{ONE}"));
    conflicts.give(0, Ours, Accepted, &text);
    let ours = text.to_string().find("ours").unwrap();
    edit(&mut conflicts, &mut text, ours..ours, "all of ");
    assert_eq!(conflicts.all().len(), 1);
    assert_eq!(conflicts.answer(0, Ours), None);
}

#[test]
fn marker_lines_are_told_from_a_sides_lines() {
    let (conflicts, _) = found(&format!("a\n{ONE}b\n"));
    let markers: Vec<_> = (0..7).filter(|line| conflicts.is_marker(*line)).collect();
    assert_eq!(markers, [1, 3, 5]);
}
