use super::*;

/// Applies `runs` to `old` with `new`'s rows, as the list would.
fn apply(old: &[char], new: &[char], runs: &[(Range<usize>, usize)]) -> Vec<char> {
    let mut result = Vec::new();
    let (mut at_old, mut at_new) = (0, 0);
    for (range, count) in runs {
        let kept = range.start - at_old;
        result.extend(&old[at_old..range.start]);
        at_new += kept;
        result.extend(&new[at_new..at_new + count]);
        (at_old, at_new) = (range.end, at_new + count);
    }
    result.extend(&old[at_old..]);
    result
}

fn runs(old: &str, new: &str) -> Vec<(Range<usize>, usize)> {
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let runs = changed_runs(&old, &new);
    assert_eq!(apply(&old, &new, &runs), new, "the runs turn old into new");
    runs
}

#[test]
fn opening_one_commit_while_another_is_open_splices_both_apart() {
    // A's files 1 and 2 go, and B's 3 and 4 arrive, with c between them untouched.
    assert_eq!(runs("A12cB", "acb34"), [(0..3, 1), (4..5, 3)]);
}

#[test]
fn nothing_changed_splices_nothing() {
    assert!(runs("abc", "abc").is_empty());
}

#[test]
fn moved_rows_and_uneven_ends_still_end_up_as_new() {
    runs("abcd", "dcba");
    runs("ab", "abcde");
    runs("abcde", "b");
    runs("", "xyz");
    runs("xyz", "");
}
