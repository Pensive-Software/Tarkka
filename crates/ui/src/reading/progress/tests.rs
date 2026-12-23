use super::*;

#[test]
fn reading_the_runs_again_reads_the_same_lines() {
    let mut progress = Progress::new(6);
    [1, 2, 4].into_iter().for_each(|line| progress.read(line));
    let mut again = Progress::new(6);
    again.read_runs(&progress.read_lines(), 6);
    assert_eq!(again.read, progress.read);
    assert_eq!(again.count(), (3, 6));
}

#[test]
fn runs_of_another_number_of_lines_read_nothing() {
    let mut progress = Progress::new(3);
    progress.read_runs(&[0..1, 2..5], 6);
    assert_eq!(progress.count(), (0, 3));
}
