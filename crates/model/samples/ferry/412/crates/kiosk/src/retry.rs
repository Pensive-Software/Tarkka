//! How long to wait between two attempts.

use std::{iter, time::Duration};

const LONGEST: Duration = Duration::from_secs(5);

/// Starts with `first` and doubles from there, up to five seconds.
pub fn waits(first: Duration) -> impl Iterator<Item = Duration> {
    iter::successors(Some(first), |&wait| Some((wait * 2).min(LONGEST)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_until_the_longest() {
        let waits: Vec<_> = waits(Duration::from_secs(1)).take(5).collect();
        assert_eq!(waits, [1, 2, 4, 5, 5].map(Duration::from_secs));
    }
}
