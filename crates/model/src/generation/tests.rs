use super::*;

#[test]
fn a_ticket_stays_current_until_the_generation_advances() {
    let mut generation = Generation::<()>::default();
    let first = generation.advance();
    assert_eq!(generation.current(), first);
    let second = generation.advance();
    assert_ne!(generation.current(), first);
    assert_eq!(generation.current(), second);
}
