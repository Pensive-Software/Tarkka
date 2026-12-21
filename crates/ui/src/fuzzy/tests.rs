use super::*;

#[test]
fn adjacent_letters_merge_into_one_range() {
    let (_, ranges) = Fuzzy::new("gui").score("morgan/gui-tooltips").unwrap();
    assert_eq!(ranges, vec![7..10]);
}
