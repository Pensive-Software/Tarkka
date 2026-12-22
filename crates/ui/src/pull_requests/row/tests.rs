use super::*;

#[test]
fn long_counts_are_shortened() {
    let shown = [0, 999, 1000, 1345, 9949, 9950, 10_723].map(short);
    assert_eq!(shown, ["0", "999", "1k", "1.3k", "9.9k", "10k", "11k"]);
}

#[test]
fn a_title_starts_with_its_area() {
    assert_eq!(area("Trains: Read the new arrivals feed"), "Trains:".len());
    assert_eq!(area("Support the 2027 timetable"), 0);
    let sentence = "Stop the board from flickering at night: it kept redrawing";
    assert_eq!(area(sentence), 0);
}
