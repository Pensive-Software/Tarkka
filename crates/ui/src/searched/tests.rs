use super::*;

#[test]
fn a_search_is_found_in_text_whatever_its_capitals() {
    assert!(found_in("Gate", "").is_empty());
    assert_eq!(found_in("Gates by the ÉGATE", " gate"), [0..4, 15..19]);
    assert_eq!(found_in("Égate by the ÉGATE", "éG"), [0..3, 14..17]);
}

#[test]
fn a_search_finds_a_word_that_lowers_differently_at_its_end() {
    assert_eq!(found_in("ΟΔΟΣ ΟΔΟΣ", "ΟΔΟΣ"), [0..8, 9..17]);
    assert!(lowered("ΟΔΟΣ ΟΔΟΣ").contains(&lowered("ΟΔΟΣ Ο")));
}
