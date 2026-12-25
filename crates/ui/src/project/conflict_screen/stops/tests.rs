use super::{Stop, Stops};

fn stop(file: usize, conflict: usize) -> Stop {
    Stop { file, conflict }
}

#[test]
fn an_answered_conflict_leads_back_to_one_left_above_it_in_the_file() {
    let stops = Stops::new([vec![false, true], vec![false]]);
    assert_eq!(stops.after(stop(0, 1)), Some(stop(0, 0)));
}

#[test]
fn a_conflict_left_waiting_can_be_skipped_and_comes_round_again() {
    let stops = Stops::new([vec![false], vec![false]]);
    assert_eq!(stops.after(stop(0, 0)), Some(stop(1, 0)));
    assert_eq!(stops.after(stop(1, 0)), Some(stop(0, 0)));
}

#[test]
fn the_last_one_waiting_leads_to_itself_and_then_to_nothing() {
    let last = Stops::new([vec![true], vec![false]]);
    assert_eq!(last.after(stop(1, 0)), Some(stop(1, 0)));
    let done = Stops::new([vec![true], vec![true]]);
    assert_eq!(done.after(stop(1, 0)), None);
}
