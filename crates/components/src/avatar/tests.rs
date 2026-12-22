use super::*;

#[test]
fn the_pattern_mirrors_its_left_half() {
    let hash = hash("leif");
    for row in 0..CELLS {
        for column in 0..CELLS {
            assert_eq!(
                filled(hash, row, column),
                filled(hash, row, CELLS - 1 - column)
            );
        }
    }
}

#[test]
fn people_get_patterns_of_their_own() {
    let pattern = |name| {
        let hash = hash(name);
        (0..CELLS * CELLS)
            .map(|cell| filled(hash, cell / CELLS, cell % CELLS))
            .collect::<Vec<_>>()
    };
    assert_ne!(pattern("leif"), pattern("ragna"));
}
