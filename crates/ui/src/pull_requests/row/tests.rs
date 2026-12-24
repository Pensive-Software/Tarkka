use super::*;

#[test]
fn long_counts_are_shortened() {
    let shown = [0, 999, 1000, 1345, 9949, 9950, 10_723].map(short);
    assert_eq!(shown, ["0", "999", "1k", "1.3k", "9.9k", "10k", "11k"]);
}

#[test]
fn a_match_keeps_its_color_over_the_ones_under_it() {
    let [area, title, found] = [0.1, 0.2, 0.3].map(|fade| HighlightStyle {
        fade_out: Some(fade),
        ..HighlightStyle::default()
    });
    let colors = [(0..8, area), (8..30, title)];
    let shown = marked(colors, vec![(4..10, found), (20..30, found)]);
    let expected = [
        (0..4, area),
        (4..10, found),
        (10..20, title),
        (20..30, found),
    ];
    assert_eq!(shown, expected);
}

#[test]
fn a_title_starts_with_its_area() {
    assert_eq!(area("Trains: Read the new arrivals feed"), "Trains:".len());
    assert_eq!(area("Support the 2027 timetable"), 0);
    let sentence = "Stop the board from flickering at night: it kept redrawing";
    assert_eq!(area(sentence), 0);
}
